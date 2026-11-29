//! Strong simple control: the same native fixed-slot contract with no index.

use crate::{Change, Record, SweepStats, encode_deadline, unpoison};
use std::sync::RwLock;

pub struct ScanSlots<V> {
    cells: Vec<RwLock<Option<Record<V>>>>,
}

impl<V> ScanSlots<V> {
    pub fn new(n: usize) -> Self {
        Self {
            cells: (0..n).map(|_| RwLock::new(None)).collect(),
        }
    }

    pub fn len(&self) -> usize {
        self.cells.len()
    }
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    pub fn read_at<R>(&self, slot: usize, now: u64, f: impl FnOnce(Option<&V>) -> R) -> R {
        let guard = unpoison(self.cells[slot].read());
        f(guard.as_ref().filter(|r| r.is_live(now)).map(|r| &r.value))
    }

    pub fn set_at(&self, slot: usize, now: u64, value: V, deadline: Option<u64>) -> Option<V> {
        encode_deadline(deadline);
        let mut guard = unpoison(self.cells[slot].write());
        let old = guard.replace(Record { value, deadline });
        drop(guard);
        old.filter(|r| r.is_live(now)).map(|r| r.value)
    }

    pub fn take_at(&self, slot: usize, now: u64) -> Option<V> {
        let mut guard = unpoison(self.cells[slot].write());
        let old = guard.take();
        drop(guard);
        old.filter(|r| r.is_live(now)).map(|r| r.value)
    }

    pub fn renew_at(&self, slot: usize, now: u64, deadline: Option<u64>) -> bool {
        encode_deadline(deadline);
        let mut guard = unpoison(self.cells[slot].write());
        let Some(record) = guard.as_mut().filter(|r| r.is_live(now)) else {
            return false;
        };
        record.deadline = deadline;
        true
    }

    pub fn update_at<R>(
        &self,
        slot: usize,
        now: u64,
        f: impl FnOnce(Option<&Record<V>>) -> (Change<V>, R),
    ) -> R {
        let mut guard = unpoison(self.cells[slot].write());
        let (change, result) = f(guard.as_ref().filter(|r| r.is_live(now)));
        let retired = match change {
            Change::Keep => None,
            Change::Delete => guard.take(),
            Change::Put(value, deadline) => {
                encode_deadline(deadline);
                guard.replace(Record { value, deadline })
            }
        };
        drop(guard);
        drop(retired);
        result
    }

    pub fn sweep_at(&self, now: u64) -> SweepStats {
        let mut stats = SweepStats::default();
        let mut retired = Vec::new();
        for cell in &self.cells {
            let mut guard = unpoison(cell.write());
            stats.examined += 1;
            let old = if guard.as_ref().is_some_and(|r| !r.is_live(now)) {
                stats.removed += 1;
                guard.take()
            } else {
                None
            };
            drop(guard);
            if let Some(old) = old {
                retired.push(old);
            }
        }
        drop(retired);
        stats
    }

    pub fn metadata_bytes(&self) -> usize {
        0
    }
    pub fn layout_bytes(&self) -> usize {
        size_of::<Self>() + self.cells.capacity() * size_of::<RwLock<Option<Record<V>>>>()
    }
}
