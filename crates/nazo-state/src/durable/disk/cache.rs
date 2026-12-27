//! Second-chance cache for one file generation. Offsets identify immutable
//! payloads under the parent index guard. No key copies or per-cold-row slots.
use ahash::RandomState;
use hashbrown::HashMap;
use parking_lot::RwLock;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) struct Cache {
    pub(super) limit: usize,
    state: RwLock<Residents>,
}

#[derive(Default)]
struct Residents {
    entries: HashMap<u64, Entry, RandomState>,
    ring: Vec<u64>,
    hand: usize,
    bytes: usize,
}

struct Entry {
    value: Arc<[u8]>,
    slot: usize,
    referenced: AtomicBool,
}

impl Cache {
    pub(super) fn new(limit: usize) -> Self {
        Self {
            limit,
            state: RwLock::default(),
        }
    }

    pub(super) fn bytes(&self) -> usize {
        self.state.read().bytes
    }

    // Inspect without admitting the value or giving it another clock turn.
    pub(super) fn key_bytes(&self, offset: u64) -> usize {
        self.state.read().entries.get(&offset).map_or(0, |entry| {
            // Bucket and control byte, ring slot and Arc allocation.
            size_of::<(u64, Entry)>()
                + 1
                + size_of::<u64>()
                + 2 * size_of::<usize>()
                + entry.value.len()
        })
    }

    pub(super) fn overhead(&self) -> usize {
        let state = self.state.read();
        size_of::<Self>()
            + state.entries.allocation_size()
            + state.ring.capacity() * size_of::<u64>()
            + state.entries.len() * 2 * size_of::<usize>()
    }

    pub(super) fn admits(&self, len: usize) -> bool {
        len != 0 && len <= self.limit
    }

    pub(super) fn read(
        &self,
        offset: u64,
        len: usize,
        read: impl FnOnce(&mut [u8]) -> io::Result<()>,
    ) -> io::Result<Arc<[u8]>> {
        if let Some(value) = self.state.read().get(offset) {
            return Ok(value);
        }
        // Read and verify into the final allocation without holding a cache lock.
        let mut value: Arc<[u8]> = std::iter::repeat_n(0, len).collect();
        read(Arc::get_mut(&mut value).unwrap())?;
        let mut state = self.state.write();
        if let Some(existing) = state.get(offset) {
            return Ok(existing);
        }
        state.insert(offset, value.clone(), self.limit);
        Ok(value)
    }

    pub(super) fn expire(&self, offset: u64) {
        if self.state.read().entries.contains_key(&offset) {
            self.state.write().remove(offset);
        }
    }

    pub(super) fn delete(&mut self, offset: u64) -> bool {
        self.state.get_mut().remove(offset)
    }

    pub(super) fn refresh(&mut self, offset: u64, value: &[u8]) {
        if self.admits(value.len()) {
            self.state
                .get_mut()
                .insert(offset, Arc::from(value), self.limit);
        }
    }
}

impl Residents {
    fn get(&self, offset: u64) -> Option<Arc<[u8]>> {
        let entry = self.entries.get(&offset)?;
        if !entry.referenced.load(Ordering::Relaxed) {
            entry.referenced.store(true, Ordering::Relaxed);
        }
        Some(entry.value.clone())
    }

    // Keep exactly one ring slot per resident, even under overwrite churn.
    fn remove(&mut self, offset: u64) -> bool {
        let Some(entry) = self.entries.remove(&offset) else {
            return false;
        };
        self.bytes -= entry.value.len();
        self.ring.swap_remove(entry.slot);
        if let Some(moved) = self.ring.get(entry.slot) {
            self.entries.get_mut(moved).unwrap().slot = entry.slot;
        }
        true
    }

    fn insert(&mut self, offset: u64, value: Arc<[u8]>, limit: usize) {
        while self.bytes > limit - value.len() {
            if self.hand >= self.ring.len() {
                self.hand = 0;
            }
            let victim = self.ring[self.hand];
            self.hand += 1;
            let entry = self.entries.get_mut(&victim).unwrap();
            if !std::mem::take(entry.referenced.get_mut()) {
                self.remove(victim);
            }
        }
        self.bytes += value.len();
        let slot = self.ring.len();
        self.ring.push(offset);
        self.entries.insert(
            offset,
            Entry {
                value,
                slot,
                referenced: AtomicBool::new(false),
            },
        );
    }
}
