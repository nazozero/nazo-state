//! Second-chance cache for one file generation. Offsets identify immutable
//! payloads under the parent index guard. No key copies or per-cold-row slots.
use ahash::RandomState;
use hashbrown::{HashMap, hash_map};
use parking_lot::RwLock;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

// For small reads a second allocation and exclusive lookup cost more than
// the saved I/O. Large reads share one result, even in disk-only mode.
pub(super) const SHARED_READ: usize = 64 * 1024;
type Load = Arc<OnceLock<io::Result<Arc<[u8]>>>>;

pub(super) struct Cache {
    pub(super) limit: usize,
    state: RwLock<Residents>,
}

#[derive(Default)]
struct Residents {
    entries: HashMap<u64, Entry, RandomState>,
    ring: Vec<u64>,
    loading: HashMap<u64, Option<Load>, RandomState>,
    hand: usize,
    bytes: usize,
}

struct Entry {
    value: Arc<[u8]>,
    // The low bit is the second chance. The ring index only changes with
    // exclusive access; concurrent hits can only set the same low bit.
    slot: AtomicUsize,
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
            // Bucket, control byte, ring slot and Arc allocation.
            size_of::<(u64, Entry)>()
                + size_of::<u64>()
                + 1
                + 2 * size_of::<usize>()
                + entry.value.len()
        })
    }

    pub(super) fn usage(&self) -> (usize, usize) {
        let state = self.state.read();
        let overhead = state.entries.allocation_size()
            + state.ring.capacity() * size_of::<u64>()
            + state.loading.allocation_size()
            + state.entries.len() * 2 * size_of::<usize>();
        (state.bytes, overhead)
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
        let cacheable = self.admits(len);
        if cacheable && let Some(value) = self.state.read().get(offset) {
            return Ok(value);
        }
        let load = || -> io::Result<_> {
            let mut value: Arc<[u8]> = std::iter::repeat_n(0, len).collect();
            read(Arc::get_mut(&mut value).unwrap())?;
            Ok(value)
        };
        if len < SHARED_READ {
            let value = load()?;
            let mut state = self.state.write();
            if let Some(existing) = state.get(offset) {
                return Ok(existing);
            }
            state.insert(offset, value.clone(), self.limit);
            return Ok(value);
        }
        // Only cold readers rendezvous. The index guard pins this generation
        // and its immutable offsets until the load and checksum finish.
        let mut state = self.state.write();
        if let Some(value) = state.get(offset) {
            return Ok(value);
        }
        // Only a second reader needs a shared result and a wakeup.
        match state.loading.entry(offset) {
            hash_map::Entry::Vacant(entry) => {
                entry.insert(None);
            }
            hash_map::Entry::Occupied(mut entry) => {
                let slot = entry.get_mut().get_or_insert_default().clone();
                drop(state);
                return copy_result(slot.wait());
            }
        }
        drop(state);

        let result = load();
        let mut state = self.state.write();
        if cacheable && let Ok(value) = &result {
            state.insert(offset, value.clone(), self.limit);
        }
        if let Some(Some(slot)) = state.loading.remove(&offset) {
            drop(state);
            let _ = slot.set(copy_result(&result));
        }
        result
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
        let slot = entry.slot.load(Ordering::Relaxed);
        if slot & 1 == 0 {
            entry.slot.store(slot | 1, Ordering::Relaxed);
        }
        Some(entry.value.clone())
    }

    // Keep exactly one ring slot per resident, even under overwrite churn.
    fn remove(&mut self, offset: u64) -> bool {
        let Some(entry) = self.entries.remove(&offset) else {
            return false;
        };
        self.bytes -= entry.value.len();
        let slot = entry.slot.into_inner() >> 1;
        self.ring.swap_remove(slot);
        if let Some(moved) = self.ring.get(slot) {
            let moved = self.entries.get_mut(moved).unwrap().slot.get_mut();
            *moved = (slot << 1) | (*moved & 1);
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
            let slot = entry.slot.get_mut();
            if *slot & 1 != 0 {
                *slot &= !1;
            } else {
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
                slot: AtomicUsize::new(slot << 1),
            },
        );
    }
}

fn copy_result(result: &io::Result<Arc<[u8]>>) -> io::Result<Arc<[u8]>> {
    result
        .as_ref()
        .cloned()
        .map_err(|e| match e.raw_os_error() {
            Some(code) => io::Error::from_raw_os_error(code),
            None => io::Error::new(e.kind(), e.to_string()),
        })
}
