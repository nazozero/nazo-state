//! WATCH is allowed while a timed-out script owns the storage scope. Keep its
//! registration in the same order as staged writes, then hand it to the native
//! key generation before protocol admission opens again.
use crate::engine::Engine;
use nazo_state::{EntryRef, KeyObserver, KeyWatch};
use std::{
    collections::BTreeMap,
    io,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    thread::ThreadId,
    time::Instant,
};

pub(crate) struct Token {
    registered: Instant,
    state: Mutex<TokenState>,
}

#[derive(Default)]
struct TokenState {
    native: Option<KeyWatch>,
    deadline: Option<Instant>,
    original: Option<Instant>,
    expired: bool,
    changed: bool,
    external: bool,
}

impl Token {
    pub(crate) fn unchanged_at(&self, now: Instant) -> bool {
        let state = self.state.lock().unwrap();
        !state.changed
            && !state.external
            && state.deadline.is_none_or(|at| at > now)
            && state
                .native
                .as_ref()
                .is_some_and(|native| native.unchanged_at(now))
    }
}

#[derive(Default)]
pub(crate) struct Scope {
    #[cfg(feature = "cluster")]
    pub(crate) routes: super::route::Queue,
    pending: AtomicBool,
    registered: AtomicBool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    pending: Vec<(Vec<u8>, Weak<Token>)>,
    active: BTreeMap<Vec<u8>, Vec<Weak<Token>>>,
}

impl Scope {
    pub(crate) fn has_registrations(&self) -> bool {
        self.registered.load(Ordering::Acquire)
    }
    pub(crate) fn register(&self, keys: &[Vec<u8>]) -> Vec<Arc<Token>> {
        self.register_at(keys, Instant::now())
    }
    pub(crate) fn register_at(&self, keys: &[Vec<u8>], at: Instant) -> Vec<Arc<Token>> {
        let mut state = self.state.lock().unwrap();
        let tokens = keys
            .iter()
            .map(|key| {
                let token = Arc::new(Token {
                    registered: at,
                    state: Mutex::default(),
                });
                state.pending.push((key.clone(), Arc::downgrade(&token)));
                token
            })
            .collect();
        self.registered.store(true, Ordering::Release);
        self.pending.store(true, Ordering::Release);
        tokens
    }

    /// Only the storage-scope owner calls this, before every logical mutation
    /// and once when the scope ends. WATCH replies need no value from the
    /// store; resolving their immutable observation here preserves exactly
    /// the same order without blocking a reactor on the script's shard locks.
    pub(crate) fn service<'a>(
        &self,
        staged: impl Fn(&[u8]) -> Option<EntryRef<'a, [u8]>>,
        original: impl Fn(&[u8]) -> Option<EntryRef<'a, [u8]>>,
    ) {
        if !self.pending.load(Ordering::Acquire) {
            return;
        }
        let mut state = self.state.lock().unwrap();
        for (key, weak) in std::mem::take(&mut state.pending) {
            let Some(token) = weak.upgrade() else {
                continue;
            };
            let mut token_state = token.state.lock().unwrap();
            let expires = staged(&key).and_then(|entry| entry.expires_at);
            token_state.expired = expires.is_some_and(|at| at <= token.registered);
            token_state.deadline = expires.filter(|at| *at > token.registered);
            token_state.original = original(&key)
                .and_then(|entry| entry.expires_at)
                .filter(|at| *at > token.registered);
            state.active.entry(key).or_default().push(weak);
        }
        self.pending.store(false, Ordering::Release);
    }

    pub(crate) fn changed(&self, key: &[u8], deleted: bool) {
        if !self.registered.load(Ordering::Acquire) {
            return;
        }
        let state = self.state.lock().unwrap();
        if let Some(tokens) = state.active.get(key) {
            for token in tokens.iter().filter_map(Weak::upgrade) {
                let mut state = token.state.lock().unwrap();
                if state.expired {
                    // Removing a key that was already expired at WATCH is not
                    // a logical change. Redis clears that expired marker.
                    if deleted {
                        state.expired = false;
                    }
                } else {
                    state.changed = true;
                }
            }
        }
    }

    fn external_change(&self, owner: ThreadId, key: &[u8]) {
        if std::thread::current().id() == owner || !self.registered.load(Ordering::Acquire) {
            return;
        }
        // Called under the publishing shard guard. Never call the store from
        // this callback or hold this mutex while acquiring a storage guard.
        let state = self.state.lock().unwrap();
        let active = state.active.get(key).into_iter().flatten();
        let pending = state
            .pending
            .iter()
            .filter(|(pending, _)| pending == key)
            .map(|(_, t)| t);
        for token in active.chain(pending).filter_map(Weak::upgrade) {
            token.state.lock().unwrap().external = true;
        }
    }

    fn publish(&self, db: &impl Engine, committed: bool) -> io::Result<()> {
        let entries: Vec<_> = self
            .state
            .lock()
            .unwrap()
            .active
            .iter()
            .flat_map(|(key, tokens)| {
                tokens
                    .iter()
                    .filter_map(Weak::upgrade)
                    .map(|token| (key.clone(), token))
                    .collect::<Vec<_>>()
            })
            .collect();
        // The observer covers external host writes between command_scope's
        // publication and these native registrations. Protocol writers still
        // wait at the exclusive admission gate throughout this handoff.
        let keys: Vec<_> = entries.iter().map(|(key, _)| key.as_slice()).collect();
        let natives = db.watch_keys(&keys)?;
        for ((_, token), native) in entries.into_iter().zip(natives) {
            let mut state = token.state.lock().unwrap();
            if !committed {
                state.changed = false;
                state.deadline = state.original;
            }
            state.native = Some(native);
        }
        Ok(())
    }
}

pub(crate) struct Guard<'a> {
    scripts: &'a super::Scripts,
    pub(crate) scope: Arc<Scope>,
    _observer: Arc<KeyObserver>,
}

impl<'a> Guard<'a> {
    pub(crate) fn new(scripts: &'a super::Scripts, db: &impl Engine) -> io::Result<Self> {
        let scope = Arc::<Scope>::default();
        let watched = Arc::downgrade(&scope);
        let owner = std::thread::current().id();
        let observer: Arc<KeyObserver> = Arc::new(move |key, _| {
            if let Some(scope) = watched.upgrade() {
                scope.external_change(owner, key);
            }
        });
        match db.observe_keys(&observer) {
            Ok(()) => {}
            // Custom atomic engines that expose no key watchers cannot serve
            // concurrent WATCH either; preserve their ordinary script support.
            Err(error) if error.kind() == io::ErrorKind::Unsupported => {}
            Err(error) => return Err(error),
        }
        *scripts.watches.lock().unwrap() = Some(scope.clone());
        Ok(Self {
            scripts,
            scope,
            _observer: observer,
        })
    }

    pub(crate) fn publish(&self, db: &impl Engine, committed: bool) -> io::Result<()> {
        if self.scope.registered.load(Ordering::Acquire) {
            self.scope.publish(db, committed)
        } else {
            Ok(())
        }
    }
}

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        *self.scripts.watches.lock().unwrap() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn external_host_write_between_scope_commit_and_native_watch_is_observed() {
        let store = nazo_state::ByteStore::new(2);
        store.set(b"key", b"old");
        let scripts = super::super::Scripts::default();
        let guard = Guard::new(&scripts, &store).unwrap();
        let token = guard.scope.register(&[b"key".to_vec()]).remove(0);
        let value = |_: &[u8]| {
            Some(EntryRef {
                allocated_bytes: 0,
                access: None,
                access_word: 0,
                no_evict: false,
                value: b"old".as_slice(),
                expires_at: None,
            })
        };
        guard.scope.service(value, value);
        // The script owner's final commit is already represented by staged
        // hooks. A different host thread in the handoff gap must remain visible.
        std::thread::scope(|threads| {
            threads
                .spawn(|| store.set(b"key", b"external"))
                .join()
                .unwrap();
        });
        guard.publish(&store, true).unwrap();
        drop(guard);
        assert!(!token.unchanged_at(Instant::now()));
    }

    #[test]
    fn failed_scope_discards_speculative_watch_dirtiness() {
        let store = nazo_state::ByteStore::new(2);
        store.set(b"key", b"old");
        let scripts = super::super::Scripts::default();
        let guard = Guard::new(&scripts, &store).unwrap();
        let token = guard.scope.register(&[b"key".to_vec()]).remove(0);
        let value = |_: &[u8]| {
            Some(EntryRef {
                allocated_bytes: 0,
                access: None,
                access_word: 0,
                no_evict: false,
                value: b"old".as_slice(),
                expires_at: None,
            })
        };
        guard.scope.service(value, value);
        guard.scope.changed(b"key", false);
        guard.publish(&store, false).unwrap();
        drop(guard);
        assert!(token.unchanged_at(Instant::now()));
        store.set(b"key", b"same generation must retire");
        assert!(!token.unchanged_at(Instant::now()));
    }
}
