//! Generation tracking is shared with the resident stores. Reads may observe
//! expiry under a shared guard before a sweep physically removes the row.
use super::{DiskStore, Index};
use crate::{KeyObserver, KeyPublication, KeyWatch, byte_memory::watch::Watches};
use std::{collections::BTreeSet, io, sync::Arc, time::Instant};

#[derive(Default)]
pub(super) struct WatchSet {
    pub(super) registrations: Watches,
    expired: BTreeSet<Box<[u8]>>,
}

impl WatchSet {
    pub(super) fn publish(&mut self, key: &[u8], kind: KeyPublication) {
        if kind == KeyPublication::Write {
            self.expired.remove(key);
        }
        self.registrations.publish(key, kind);
    }

    pub(super) fn expire(&mut self, key: &[u8], registering: bool) {
        if (registering || self.registrations.has_listeners()) && !self.expired.contains(key) {
            self.expired.insert(key.into());
            self.registrations.touch(key);
        }
    }

    pub(super) fn was_expired(&self, key: &[u8]) -> bool {
        self.expired.contains(key)
    }

    pub(super) fn reclaim(&mut self, key: &[u8]) {
        if !self.expired.remove(key) {
            self.registrations.touch(key);
        }
    }
}

impl Index {
    pub(super) fn take_watches_from(&mut self, old: &mut Self) {
        let watches = old.watches.get_mut();
        // A concurrent read can expire a row after the compactor's snapshot.
        // A later write removes the marker before the replacement is installed.
        for key in &watches.expired {
            self.rows.remove(key);
        }
        self.watches.get_mut().registrations = std::mem::take(&mut watches.registrations);
    }
}

impl DiskStore {
    /// Observe physical key publications. The caller retains the observer.
    #[doc(hidden)]
    pub fn observe_keys(&self, observer: &Arc<KeyObserver>) -> io::Result<()> {
        let mut state = self.state.write();
        state.healthy()?;
        let watches = state.index.watches.get_mut();
        watches.registrations.observe(observer);
        Ok(())
    }

    /// Capture key generations and deadlines without loading their values.
    #[doc(hidden)]
    pub fn watch_keys(&self, keys: &[&[u8]]) -> io::Result<Vec<KeyWatch>> {
        let mut state = self.state.write();
        state.healthy()?;
        let index = &mut state.index;
        let watches = index.watches.get_mut();
        let now = Instant::now();
        let lazy = self.expiry.lazy(crate::native::unix_millis);
        keys.iter()
            .map(|&key| {
                let mut deadline = index.rows.get(key).and_then(|pos| pos.deadline);
                if deadline.is_some_and(|at| at <= now) {
                    // A write pause defers the invalidation until reclamation.
                    // Otherwise this watch starts after the expired generation.
                    if lazy {
                        watches.expire(key, true);
                    }
                    deadline = None;
                }
                watches.registrations.register(key, deadline)
            })
            .collect()
    }
}
