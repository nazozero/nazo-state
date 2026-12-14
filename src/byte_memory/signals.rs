//! Cold publication signals registered under the same shard guard as values.
use std::{
    collections::BTreeMap,
    sync::{
        Arc, OnceLock, Weak,
        atomic::{AtomicBool, Ordering},
    },
};

type Pulse = dyn Fn() + Send + Sync;
type SignalMap = BTreeMap<Arc<[u8]>, Weak<ChangeSignal>>;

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
pub(super) struct Signals(Option<Box<SignalMap>>);

impl Signals {
    pub(super) fn is_empty(&self) -> bool {
        self.0.is_none()
    }

    pub(super) fn register(&mut self, key: Arc<[u8]>) -> Arc<ChangeSignal> {
        let signal = Arc::new(ChangeSignal::default());
        self.0
            .get_or_insert_with(Default::default)
            .insert(key, Arc::downgrade(&signal));
        signal
    }
    #[inline]
    pub(super) fn touch(&mut self, key: &[u8]) {
        if self.0.is_some() {
            self.notify(key)
        }
    }
    #[cold]
    fn notify(&mut self, key: &[u8]) {
        let Some(entries) = &mut self.0 else { return };
        let signal = entries.remove(key).and_then(|signal| signal.upgrade());
        if entries.is_empty() {
            self.0 = None;
        }
        if let Some(signal) = signal {
            signal.changed();
        }
    }
    fn forget(&mut self, key: &[u8], signal: &Arc<ChangeSignal>) {
        if let Some(entries) = &mut self.0 {
            if entries
                .get(key)
                .is_some_and(|old| old.as_ptr() == Arc::as_ptr(signal))
            {
                entries.remove(key);
            }
            if entries.is_empty() {
                self.0 = None;
            }
        }
    }
}

impl super::ByteStore {
    pub(crate) fn change_signal(&self, key: Arc<[u8]>) -> Arc<ChangeSignal> {
        let (_, shard) = self.write_route(&key);
        self.shards[shard].table.write().signals.register(key)
    }
    pub(crate) fn forget_signal(&self, key: &[u8], signal: &Arc<ChangeSignal>) {
        let (_, shard) = self.write_route(key);
        self.shards[shard].table.write().signals.forget(key, signal);
    }
}
