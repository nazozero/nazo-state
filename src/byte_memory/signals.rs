//! Cold publication signals registered under the same shard guard as values.
use std::{
    collections::BTreeMap,
    sync::{
        Arc, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

type Pulse = dyn Fn() + Send + Sync;
pub(super) type SignalMap = BTreeMap<Arc<[u8]>, Weak<ChangeSignal>>;

#[derive(Default)]
pub(crate) struct ChangeSignal {
    changed: AtomicBool,
    pulse: OnceLock<Arc<Pulse>>,
}

impl ChangeSignal {
    pub(crate) fn attach(&self, pulse: Arc<Pulse>) {
        let _ = self.pulse.set(pulse);
        if self.changed.load(Ordering::Acquire) {
            self.pulse.get().unwrap()();
        }
    }
    fn changed(&self) {
        self.changed.store(true, Ordering::Release);
        if let Some(pulse) = self.pulse.get() {
            pulse();
        }
    }
}

#[derive(Default)]
pub(super) struct Signals(pub(super) Option<Box<Tracking>>);

// Allocate a single shard-local owner only on the first subscription.
// Without key-watch the owner remains exactly the original map.
#[cfg(feature = "key-watch")]
use super::watch::Tracking;
#[cfg(not(feature = "key-watch"))]
#[derive(Default)]
pub(super) struct Tracking {
    signals: SignalMap,
}

impl Signals {
    pub(super) fn is_empty(&self) -> bool {
        self.0.as_ref().is_none_or(|t| t.signals.is_empty())
    }

    pub(super) fn register_signal(&mut self, key: Arc<[u8]>) -> Arc<ChangeSignal> {
        let signal = Arc::new(ChangeSignal::default());
        self.0
            .get_or_insert_with(Default::default)
            .signals
            .insert(key, Arc::downgrade(&signal));
        signal
    }
    pub(super) fn fire(&mut self, key: &[u8]) {
        let Some(entries) = &mut self.0 else { return };
        let signal = entries
            .signals
            .remove(key)
            .and_then(|signal| signal.upgrade());
        self.retire_if_empty();
        if let Some(signal) = signal {
            signal.changed();
        }
    }
    fn retire_if_empty(&mut self) {
        #[cfg(feature = "key-watch")]
        if self.has_listeners() {
            return;
        }
        if self.is_empty() {
            self.0 = None;
        }
    }
    fn forget(&mut self, key: &[u8], signal: &Arc<ChangeSignal>) {
        if let Some(entries) = &mut self.0 {
            if entries
                .signals
                .get(key)
                .is_some_and(|old| old.as_ptr() == Arc::as_ptr(signal))
            {
                entries.signals.remove(key);
            }
            self.retire_if_empty();
        }
    }
}

impl super::ByteStore {
    pub(crate) fn change_signal(&self, key: Arc<[u8]>) -> Arc<ChangeSignal> {
        let (_, shard) = self.write_route(&key);
        self.shards[shard]
            .table
            .write()
            .signals
            .register_signal(key)
    }
    pub(crate) fn forget_signal(&self, key: &[u8], signal: &Arc<ChangeSignal>) {
        let (_, shard) = self.write_route(key);
        self.shards[shard].table.write().signals.forget(key, signal);
    }
}
