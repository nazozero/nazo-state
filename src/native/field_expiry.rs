//! Per-store advisory timers. Publication signals invalidate stale deadlines.
use super::{HashExpireCondition, NativeBackend, expire_hash_fields, hash_next_expiration};
use crate::{ByteStore, Change, TransactionEdit, byte_memory::signals::ChangeSignal};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

struct Alarm {
    at: u64,
    _signal: Option<Arc<ChangeSignal>>,
}

pub(super) fn condition_allows(old: u64, new: u64, condition: HashExpireCondition) -> bool {
    match condition {
        HashExpireCondition::Always => true,
        HashExpireCondition::Nx => old == 0,
        HashExpireCondition::Xx => old != 0,
        HashExpireCondition::Gt => old != 0 && new > old,
        HashExpireCondition::Lt => old == 0 || new < old,
    }
}
fn next_expiration(value: &[u8]) -> io::Result<Option<u64>> {
    if matches!(value, [super::ESC, b'y' | b'Y', ..]) {
        super::stream::idempotency::next_expiration(value)
    } else if super::set::expiry::timed(Some(value)) {
        super::set_next_expiration(value)
    } else {
        hash_next_expiration(value)
    }
}
fn expire_subkeys(value: &[u8], now: u64) -> io::Result<Change<Vec<u8>>> {
    if matches!(value, [super::ESC, b'y' | b'Y', ..]) {
        super::stream::idempotency::expire(value, now)
    } else if super::set::expiry::timed(Some(value)) {
        super::expire_set_members(value, now)
    } else {
        expire_hash_fields(value, now)
    }
}
#[derive(Default)]
struct State {
    alarms: BTreeMap<Arc<[u8]>, Alarm>,
    order: BTreeSet<(u64, Arc<[u8]>)>,
}
pub(crate) struct Scheduler {
    state: parking_lot::Mutex<State>,
    running: parking_lot::Mutex<()>,
    next: AtomicU64,
    next_idmp: AtomicU64,
    enabled: AtomicBool,
    #[cfg(feature = "replication")]
    replica: AtomicBool,
    pause_until: AtomicU64,
}
impl Default for Scheduler {
    fn default() -> Self {
        Self {
            state: Default::default(),
            running: Default::default(),
            next: AtomicU64::new(u64::MAX),
            next_idmp: AtomicU64::new(0),
            enabled: AtomicBool::new(true),
            #[cfg(feature = "replication")]
            replica: AtomicBool::new(false),
            pause_until: AtomicU64::new(0),
        }
    }
}
impl Scheduler {
    fn paused(&self, now: u64) -> bool {
        let until = self.pause_until.load(Ordering::Acquire);
        if until > now {
            return true;
        }
        if until != 0 {
            let _ =
                self.pause_until
                    .compare_exchange(until, 0, Ordering::AcqRel, Ordering::Acquire);
        }
        false
    }
    fn resume_ordinary(&self) {
        let mut state = self.state.lock();
        // Re-enabling ordinary expiry or ending a pause early must make its
        // alarms eligible immediately, without polling them while disabled.
        for (_, key) in std::mem::take(&mut state.order) {
            state.alarms.get_mut(&key).unwrap().at = 0;
            state.order.insert((0, key));
        }
        self.next.store(
            state.order.first().map_or(u64::MAX, |(at, _)| *at),
            Ordering::Release,
        );
    }

    fn note(&self, key: &[u8]) {
        let mut state = self.state.lock();
        if let Some((key, alarm)) = state.alarms.get_key_value(key) {
            if alarm.at == 0 {
                return;
            }
            let (key, old) = (key.clone(), alarm.at);
            state.order.remove(&(old, key.clone()));
            state.alarms.get_mut(&key).unwrap().at = 0;
            state.order.insert((0, key));
        } else {
            let key: Arc<[u8]> = key.into();
            state.alarms.insert(
                key.clone(),
                Alarm {
                    at: 0,
                    _signal: None,
                },
            );
            state.order.insert((0, key));
        }
        self.next.store(0, Ordering::Release);
    }
    fn ready(&self, now: u64, budget: usize) -> Vec<Arc<[u8]>> {
        if self.next.load(Ordering::Acquire) > now {
            return Vec::new();
        }
        let mut state = self.state.lock();
        let mut keys = Vec::new();
        while keys.len() < budget && state.order.first().is_some_and(|(at, _)| *at <= now) {
            let (_, key) = state.order.pop_first().unwrap();
            state.alarms.remove(&key);
            keys.push(key);
        }
        self.next.store(
            state.order.first().map_or(u64::MAX, |(at, _)| *at),
            Ordering::Release,
        );
        keys
    }
    fn schedule(self: &Arc<Self>, key: Arc<[u8]>, at: u64, signal: Arc<ChangeSignal>) {
        {
            let mut state = self.state.lock();
            let at = if let Some(old) = state.alarms.remove(&key) {
                state.order.remove(&(old.at, key.clone()));
                at.min(old.at)
            } else {
                at
            };
            state.alarms.insert(
                key.clone(),
                Alarm {
                    at,
                    _signal: Some(signal.clone()),
                },
            );
            state.order.insert((at, key.clone()));
            self.next
                .store(state.order.first().unwrap().0, Ordering::Release);
        }
        let queue = Arc::downgrade(self);
        signal.attach(Arc::new(move || {
            if let Some(queue) = queue.upgrade() {
                queue.note(&key);
            }
        }));
    }
    fn sweep_ready(
        self: &Arc<Self>,
        raw: &ByteStore,
        backend: &impl NativeBackend,
        budget: usize,
        ordinary: bool,
        ordinary_resume: u64,
    ) -> io::Result<usize> {
        let now = backend.native_time_millis();
        // Stream producer expiry runs independently of key/hash/set active
        // expiry (including on replicas), at the one-second maintenance rate.
        let idmp_at = self.next_idmp.load(Ordering::Relaxed);
        let idmp_due = now >= idmp_at;
        #[cfg(all(test, not(feature = "search"), feature = "persistence"))]
        let idmp_due = super::admission_test_hook::take_idmp_due() || idmp_due;
        let idmp_next = if idmp_due {
            now.saturating_add(1000)
        } else {
            idmp_at
        };
        if idmp_due {
            self.next_idmp.store(idmp_next, Ordering::Relaxed);
        }
        let keys = self.ready(now, budget);
        let mut count = 0;
        for (index, key) in keys.iter().enumerate() {
            let signal = raw.change_signal(key.clone());
            let _peek = crate::AccessNoTouch::enter();
            let mut alarm = None;
            let staged = backend
                .native_set_store()
                .and_then(|store| {
                    store.edit_hash(key, &mut |view, deadline| {
                        let mut ops = super::FieldEdits::new();
                        alarm = if ordinary {
                            view.due(now, &mut |k| {
                                ops.push((k.to_vec(), super::FieldState::Absent))
                            })
                            .map(|at| {
                                let next = at.saturating_add(1);
                                deadline.map_or(next, |d| {
                                    next.min(
                                        now.saturating_add(
                                            d.saturating_duration_since(
                                                backend.native_time_instant(),
                                            )
                                            .as_millis()
                                                as u64,
                                        ),
                                    )
                                })
                            })
                        } else {
                            Some(ordinary_resume)
                        };
                        Ok(ops)
                    })
                })
                .map(|res| res.map(|()| (alarm, ordinary)))
                .or_else(|| {
                    super::set::stage(backend, &[key], 0, super::set::Scope::Purge, |store| {
                        if !ordinary {
                            return Ok((Some(ordinary_resume), false));
                        }
                        let deadline = store.staged_set(key).unwrap().1;
                        let next = store.staged_members(key).unwrap().purge(now).map(|at| {
                            let next = at.saturating_add(1);
                            deadline.map_or(next, |d| {
                                next.min(
                                    now.saturating_add(
                                        d.saturating_duration_since(backend.native_time_instant())
                                            .as_millis()
                                            as u64,
                                    ),
                                )
                            })
                        });
                        Ok((next, true))
                    })
                });
            drop(_peek);
            let next = staged.unwrap_or_else(|| {
                backend
                    .native_update(key, |entry| {
                        let result = (|| {
                            let Some(entry) = entry else {
                                // Removing an obsolete advisory alarm is not an active
                                // expiry visit when ordinary maintenance is disabled.
                                return Ok((Change::Keep, (None, ordinary)));
                            };
                            let stream = matches!(entry.value, [super::ESC, b'y' | b'Y', ..]);
                            if stream && !idmp_due {
                                return Ok((Change::Keep, (Some(idmp_next), false)));
                            }
                            if !stream && !ordinary {
                                return Ok((Change::Keep, (Some(ordinary_resume), false)));
                            }
                            let mut change = expire_subkeys(entry.value, now)?;
                            let next = match &change {
                                Change::Keep => next_expiration(entry.value)?,
                                Change::Delete => None,
                                Change::Put { value, .. } => next_expiration(value)?,
                            }
                            .map(|at| at.saturating_add(1));
                            if let Change::Put { expires_at, .. } = &mut change {
                                *expires_at = entry.expires_at;
                            }
                            let next = next.map(|at| match entry.expires_at {
                                Some(key_deadline) => at.min(
                                    now.saturating_add(
                                        key_deadline
                                            .saturating_duration_since(
                                                backend.native_time_instant(),
                                            )
                                            .as_millis()
                                            as u64,
                                    ),
                                ),
                                None => at,
                            });
                            Ok((change, (next, true)))
                        })();
                        match result {
                            Ok((change, next)) => (change, Ok(next)),
                            Err(error) => (Change::Keep, Err(error)),
                        }
                    })
                    .and_then(|r| r)
            });
            match next {
                Ok((next, visited)) => {
                    count += usize::from(visited);
                    if let Some(at) = next {
                        self.schedule(key.clone(), at, signal);
                    } else {
                        raw.forget_signal(key, &signal);
                    }
                }
                Err(error) => {
                    raw.forget_signal(key, &signal);
                    for pending in &keys[index..] {
                        self.note(pending);
                    }
                    return Err(error);
                }
            }
        }
        Ok(count)
    }
}

/// Whether a replacement needs the native field-expiration scheduler.
#[doc(hidden)]
#[inline]
pub fn has_subexpiry(value: &[u8]) -> bool {
    match value {
        [super::ESC, b'e' | b'E' | b'u' | b'U', ..] => true,
        [super::ESC, b'y' | b'Y', ..] => super::stream::idempotency::tracked(value),
        _ => false,
    }
}

#[doc(hidden)]
pub fn note_subexpiry_edit(
    backend: &(impl NativeBackend + ?Sized),
    key: &[u8],
    edit: &TransactionEdit,
) {
    let value = match edit {
        TransactionEdit::Value(Change::Put { value, .. })
        | TransactionEdit::Put { value, .. }
        | TransactionEdit::Representation { value, .. } => value,
        _ => return,
    };
    if has_subexpiry(value) {
        backend.native_note_subexpiry(key);
    }
}

impl ByteStore {
    pub(crate) fn note_subexpiry(&self, key: &[u8]) {
        self.native_expiry.get_or_init(Default::default).note(key);
    }
    pub(crate) fn set_active_expiry(&self, enabled: bool) {
        let queue = self.native_expiry.get_or_init(Default::default);
        let _running = queue.running.lock();
        if !queue.enabled.swap(enabled, Ordering::AcqRel) && enabled {
            queue.resume_ordinary();
        }
    }
    pub(crate) fn active_expiry_enabled(&self) -> bool {
        self.native_expiry.get().is_none_or(|queue| {
            let enabled = queue.enabled.load(Ordering::Acquire);
            #[cfg(feature = "replication")]
            let enabled = enabled && !queue.replica.load(Ordering::Acquire);
            enabled
                && (queue.pause_until.load(Ordering::Acquire) == 0
                    || !queue.paused(self.native_time_millis()))
        })
    }
    #[cfg(feature = "replication")]
    pub(crate) fn set_replica_mode(&self, replica: bool) {
        let queue = self.native_expiry.get_or_init(Default::default);
        let _running = queue.running.lock();
        if queue.replica.swap(replica, Ordering::AcqRel) && !replica {
            queue.resume_ordinary();
        }
    }
    #[cfg(feature = "replication")]
    pub(crate) fn replica_mode(&self) -> bool {
        self.native_expiry
            .get()
            .is_some_and(|q| q.replica.load(Ordering::Acquire))
    }
    #[inline]
    pub(crate) fn expiry_pause_armed(&self) -> bool {
        self.native_expiry
            .get()
            .is_some_and(|queue| queue.pause_until.load(Ordering::Acquire) != 0)
    }
    pub(crate) fn lazy_expiry_enabled(&self) -> bool {
        self.native_expiry.get().is_none_or(|queue| {
            #[cfg(feature = "replication")]
            if queue.replica.load(Ordering::Acquire) {
                return false;
            }
            queue.pause_until.load(Ordering::Acquire) == 0
                || !queue.paused(self.native_time_millis())
        })
    }
    pub(crate) fn set_expiry_pause(&self, until: u64) {
        let queue = self.native_expiry.get_or_init(Default::default);
        let _running = queue.running.lock();
        queue.pause_until.store(until, Ordering::Release);
        if until == 0 || until <= self.native_time_millis() {
            queue.resume_ordinary();
        }
    }
    pub(crate) fn mark_native_expiry_rebuild(&self) {
        self.native_expiry_rebuild.store(true, Ordering::Release);
    }
    pub(crate) fn sweep_native_expiry(
        &self,
        backend: &impl NativeBackend,
        budget: usize,
    ) -> io::Result<usize> {
        self.sweep_native_expiry_with(backend, budget, || Ok(()))
    }
    pub(crate) fn sweep_native_expiry_with(
        &self,
        backend: &impl NativeBackend,
        budget: usize,
        sweep_keys: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<usize> {
        let queue = self.native_expiry.get_or_init(Default::default);
        let Some(_running) = queue.running.try_lock() else {
            return Ok(0);
        };
        let ordinary_enabled = queue.enabled.load(Ordering::Acquire);
        #[cfg(feature = "replication")]
        let ordinary_enabled = ordinary_enabled && !queue.replica.load(Ordering::Acquire);
        let ordinary = ordinary_enabled && !queue.paused(backend.native_time_millis());
        let ordinary_resume = if ordinary_enabled {
            queue.pause_until.load(Ordering::Acquire)
        } else {
            u64::MAX
        };
        if self.native_expiry_rebuild.swap(false, Ordering::AcqRel) {
            let scanned = self.visit_live_rows(|key, value| {
                if has_subexpiry(value) {
                    self.note_subexpiry(key);
                }
                Ok(())
            });
            if let Err(error) = scanned {
                self.mark_native_expiry_rebuild();
                return Err(error);
            }
        }
        let visited = queue.sweep_ready(self, backend, budget, ordinary, ordinary_resume)?;
        if ordinary {
            sweep_keys()?;
        }
        Ok(visited)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::EntryRef;
    use std::time::{Duration, Instant};

    struct Failing<'a> {
        raw: &'a ByteStore,
        fail: AtomicBool,
    }
    impl NativeBackend for Failing<'_> {
        fn native_read_many<R>(
            &self,
            keys: &[&[u8]],
            read: impl FnOnce(&[Option<&[u8]>]) -> R,
        ) -> io::Result<R> {
            self.raw.native_read_many(keys, read)
        }
        fn native_put_many(&self, pairs: &[(&[u8], &[u8])]) -> io::Result<()> {
            self.raw.native_put_many(pairs)
        }
        fn native_ttl(&self, key: &[u8]) -> io::Result<Option<Option<Duration>>> {
            self.raw.native_ttl(key)
        }
        fn native_expire(&self, key: &[u8], at: Option<Instant>) -> io::Result<bool> {
            self.raw.native_expire(key, at)
        }
        fn native_read<R>(
            &self,
            key: &[u8],
            read: impl FnOnce(Option<&[u8]>) -> R,
        ) -> io::Result<R> {
            self.raw.native_read(key, read)
        }
        fn native_update<R>(
            &self,
            key: &[u8],
            edit: impl FnOnce(Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, R),
        ) -> io::Result<R> {
            if self.fail.swap(false, Ordering::AcqRel) {
                Err(io::Error::other("injected expiry write failure"))
            } else {
                self.raw.native_update(key, edit)
            }
        }
    }

    #[test]
    fn failed_cycle_retains_every_drained_key() -> io::Result<()> {
        let raw = ByteStore::new(2);
        let backend = Failing {
            raw: &raw,
            fail: AtomicBool::new(true),
        };
        for key in [b"a", b"b", b"c"] {
            let value = super::super::ordered::write(
                b'e',
                1,
                [[b"field".as_slice(), b"value", &1u64.to_le_bytes()]],
            )?;
            raw.native_update(key, |_| (value, ()))?;
        }
        assert!(raw.sweep_native_expiry(&backend, 3).is_err());
        for key in [b"a", b"b", b"c"] {
            assert!(raw.contains_key(key));
        }
        assert_eq!(raw.sweep_native_expiry(&backend, 3)?, 3);
        for key in [b"a", b"b", b"c"] {
            assert!(!raw.contains_key(key));
        }
        Ok(())
    }

    #[test]
    fn disabling_waits_for_the_active_cycle_to_finish() {
        let raw = ByteStore::new(2);
        raw.set_active_expiry(true);
        let queue = raw.native_expiry.get().unwrap();
        let running = queue.running.lock();
        std::thread::scope(|scope| {
            let (entered, waiting) = std::sync::mpsc::channel();
            let (finished, result) = std::sync::mpsc::channel();
            let raw = &raw;
            scope.spawn(move || {
                entered.send(()).unwrap();
                raw.set_active_expiry(false);
                finished.send(()).unwrap();
            });
            waiting.recv().unwrap();
            assert!(result.recv_timeout(Duration::from_millis(10)).is_err());
            drop(running);
            result.recv_timeout(Duration::from_secs(1)).unwrap();
        });
        assert!(!raw.active_expiry_enabled());
    }
}
