//! Per-store advisory timers. Publication signals invalidate stale deadlines.
use super::{HashExpireCondition, NativeBackend};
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

pub(super) fn expired(at: u64, now: u64) -> bool {
    at != 0 && at < now
}

pub(super) fn lazy_now(backend: &impl NativeBackend) -> u64 {
    if backend.native_lazy_expiry_enabled() {
        backend.native_time_millis()
    } else {
        0
    }
}

pub(super) fn retain_live(at: u64, now: u64, next: &mut Option<u64>) -> bool {
    if expired(at, now) {
        return false;
    }
    if at != 0 {
        *next = Some(next.map_or(at, |old| old.min(at)));
    }
    true
}

pub(super) fn ttl(at: Option<u64>, now: u64, absolute: bool, seconds: bool) -> i64 {
    match at {
        None => -2,
        Some(0) => -1,
        Some(t) if t < now => -2,
        Some(t) => {
            let t = if absolute { t } else { t - now };
            if seconds {
                t.div_ceil(1000) as i64
            } else {
                t as i64
            }
        }
    }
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
fn expire_subkeys(value: &[u8], now: u64) -> io::Result<(Change<Vec<u8>>, Option<u64>)> {
    if matches!(value, [super::ESC, b'y' | b'Y', ..]) {
        super::stream::idempotency::expire(value, now)
    } else if super::set::expiry::timed(Some(value)) {
        super::set::expiry::sweep(value, now)
    } else {
        super::hash::expiry::sweep(value, now)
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

    pub(crate) fn note(&self, key: &[u8]) {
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
    fn schedule(self: &Arc<Self>, key: Arc<[u8]>, at: u64, signal: Option<Arc<ChangeSignal>>) {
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
                    _signal: signal.clone(),
                },
            );
            state.order.insert((at, key.clone()));
            self.next
                .store(state.order.first().unwrap().0, Ordering::Release);
        }
        let Some(signal) = signal else { return };
        let queue = Arc::downgrade(self);
        signal.attach(Arc::new(move || {
            if let Some(queue) = queue.upgrade() {
                queue.note(&key);
            }
        }));
    }
    fn sweep_ready(
        self: &Arc<Self>,
        raw: Option<&ByteStore>,
        backend: &impl NativeBackend,
        now: u64,
        budget: usize,
        ordinary: bool,
        ordinary_resume: u64,
    ) -> io::Result<usize> {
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
        let wake_at = |at: u64, deadline: Option<crate::time::Instant>| {
            // A field is still live at the exact deadline. A key is not.
            let next = at.saturating_add(1);
            deadline.map_or(next, |d| {
                let left = d.saturating_duration_since(backend.native_time_instant());
                next.min(now.saturating_add(left.as_millis() as u64))
            })
        };
        let keys = self.ready(now, budget);
        let mut count = 0;
        for (index, key) in keys.iter().enumerate() {
            let signal = raw.map(|raw| raw.change_signal(key.clone()));
            // Both resident edits and packed fallbacks are maintenance.
            // Merely checking a dormant alarm must not count as a client read.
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
                            .map(|at| wake_at(at, deadline))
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
                        let next = store
                            .staged_members(key)
                            .unwrap()
                            .purge(now)
                            .map(|at| wake_at(at, deadline));
                        Ok((next, true))
                    })
                });
            let next = staged.unwrap_or_else(|| {
                let edit = |entry: Option<crate::EntryRef<'_, [u8]>>| {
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
                        // Disk indexes only the tag. Opaque bytes can share a
                        // timed collection prefix without being a collection.
                        // The backend verifies the read before calling this edit.
                        let (mut change, next) = match expire_subkeys(entry.value, now) {
                            Err(e)
                                if raw.is_none()
                                    && !stream
                                    && e.kind() == io::ErrorKind::InvalidData =>
                            {
                                return Ok((Change::Keep, (None, false)));
                            }
                            result => result?,
                        };
                        if let Change::Put { expires_at, .. } = &mut change {
                            *expires_at = entry.expires_at;
                        }
                        let next = next.map(|at| wake_at(at, entry.expires_at));
                        Ok((change, (next, true)))
                    })();
                    match result {
                        Ok((change, next)) => (change, Ok(next)),
                        Err(error) => (Change::Keep, Err(error)),
                    }
                };
                if raw.is_some() {
                    backend.native_update(key, edit)?
                } else {
                    backend.native_indexed_update(key, super::WriteIntent::All, edit)?
                }
            });
            match next {
                Ok((next, visited)) => {
                    count += usize::from(visited);
                    if let Some(at) = next {
                        self.schedule(key.clone(), at, signal);
                    } else if let (Some(raw), Some(signal)) = (raw, signal) {
                        raw.forget_signal(key, &signal);
                    }
                }
                Err(error) => {
                    if let (Some(raw), Some(signal)) = (raw, signal) {
                        raw.forget_signal(key, &signal);
                    }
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
        self.native_expiry
            .get_or_init(Default::default)
            .set_active(enabled);
    }
    pub(crate) fn active_expiry_enabled(&self) -> bool {
        self.native_expiry
            .get()
            .is_none_or(|queue| queue.active(self))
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
        self.native_expiry
            .get()
            .is_none_or(|queue| queue.lazy(|| self.native_time_millis()))
    }
    pub(crate) fn set_expiry_pause(&self, until: u64) {
        self.native_expiry
            .get_or_init(Default::default)
            .pause(self, until);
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
        self.native_expiry.get_or_init(Default::default).sweep(
            Some(self),
            backend,
            budget,
            sweep_keys,
        )
    }
}

impl Scheduler {
    pub(crate) fn set_active(&self, enabled: bool) {
        let _running = self.running.lock();
        if !self.enabled.swap(enabled, Ordering::AcqRel) && enabled {
            self.resume_ordinary();
        }
    }
    pub(crate) fn active(&self, backend: &impl NativeBackend) -> bool {
        self.enabled.load(Ordering::Acquire) && self.lazy(|| backend.native_time_millis())
    }
    pub(crate) fn lazy(&self, now: impl FnOnce() -> u64) -> bool {
        #[cfg(feature = "replication")]
        if self.replica.load(Ordering::Acquire) {
            return false;
        }
        self.pause_until.load(Ordering::Acquire) == 0 || !self.paused(now())
    }
    pub(crate) fn pause(&self, backend: &impl NativeBackend, until: u64) {
        let _running = self.running.lock();
        let previous = self.pause_until.swap(until, Ordering::AcqRel);
        // A paused sweep may have parked ordinary alarms at the old deadline.
        if until < previous || until == 0 || until <= backend.native_time_millis() {
            self.resume_ordinary();
        }
    }
    pub(crate) fn sweep(
        self: &Arc<Self>,
        raw: Option<&ByteStore>,
        backend: &impl NativeBackend,
        budget: usize,
        sweep_keys: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<usize> {
        let Some(_running) = self.running.try_lock() else {
            return Ok(0);
        };
        let ordinary_enabled = self.enabled.load(Ordering::Acquire);
        #[cfg(feature = "replication")]
        let ordinary_enabled = ordinary_enabled && !self.replica.load(Ordering::Acquire);
        if let Some(raw) = raw
            && raw.native_expiry_rebuild.swap(false, Ordering::AcqRel)
        {
            let scanned = raw.visit_live_payloads(|key, value| {
                if value.has_subexpiry() {
                    self.note(key);
                }
                Ok(())
            });
            if let Err(error) = scanned {
                raw.mark_native_expiry_rebuild();
                return Err(error);
            }
        }
        let now = backend.native_time_millis();
        let ordinary = ordinary_enabled && !self.paused(now);
        let ordinary_resume = if ordinary_enabled {
            self.pause_until.load(Ordering::Acquire)
        } else {
            u64::MAX
        };
        let visited = self.sweep_ready(raw, backend, now, budget, ordinary, ordinary_resume)?;
        if ordinary {
            sweep_keys()?;
        }
        Ok(visited)
    }
}

#[cfg(test)]
#[path = "../../tests/unit/native/field_expiry.rs"]
mod tests;
