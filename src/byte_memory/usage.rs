//! Exact owned allocation accounting, updated at the table publication boundary.
use super::Table;
use parking_lot::{RwLock, RwLockReadGuard, RwLockUpgradableReadGuard, RwLockWriteGuard};
use std::{
    ops::{Deref, DerefMut},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MemoryUsage {
    pub allocated_bytes: usize,
    pub payload_bytes: usize,
    pub keys: usize,
    pub peak_bytes: usize,
}
#[derive(Default)]
pub(super) struct Totals {
    allocated: AtomicUsize,
    payload: AtomicUsize,
    keys: AtomicUsize,
    peak: AtomicUsize,
}
impl Totals {
    pub(super) fn add_base(&self, bytes: usize) {
        let current = self
            .allocated
            .fetch_add(bytes, Ordering::Relaxed)
            .saturating_add(bytes);
        self.peak.fetch_max(current, Ordering::Relaxed);
    }
    fn delta(target: &AtomicUsize, before: usize, after: usize) -> usize {
        if after > before {
            target.fetch_add(after - before, Ordering::Relaxed) + (after - before)
        } else if before > after {
            target.fetch_sub(before - after, Ordering::Relaxed) - (before - after)
        } else {
            target.load(Ordering::Relaxed)
        }
    }
    pub(super) fn read(&self) -> MemoryUsage {
        MemoryUsage {
            allocated_bytes: self.allocated.load(Ordering::Relaxed),
            payload_bytes: self.payload.load(Ordering::Relaxed),
            keys: self.keys.load(Ordering::Relaxed),
            peak_bytes: self.peak.load(Ordering::Relaxed),
        }
    }
}

// The last exact table summary is accessed only while the corresponding
// table write guard (or exclusive get_mut borrow) is held. Atomics keep the
// owner Sync without UnsafeCell or a second lock; they are not an unlocked
// snapshot API and no read-side path consults them.
struct Accounting {
    totals: Arc<Totals>,
    allocated: AtomicUsize,
    payload: AtomicUsize,
    keys: AtomicUsize,
}
impl Accounting {
    fn new(totals: Arc<Totals>) -> Self {
        // Table::default has no owned allocation, payload, or resident keys.
        Self {
            totals,
            allocated: AtomicUsize::new(0),
            payload: AtomicUsize::new(0),
            keys: AtomicUsize::new(0),
        }
    }
    fn publish(&self, after: MemoryUsage) {
        let before = MemoryUsage {
            allocated_bytes: self.allocated.load(Ordering::Relaxed),
            payload_bytes: self.payload.load(Ordering::Relaxed),
            keys: self.keys.load(Ordering::Relaxed),
            peak_bytes: 0,
        };
        // Each existing delta condition also guards its private cache store.
        // Unchanged counts need neither store, while exact post-images and
        // global totals still publish before releasing the same table guard.
        // Callback unwinding reaches this boundary as before; a failed internal
        // accounting invariant is not a recoverable publication protocol.
        if before.allocated_bytes != after.allocated_bytes {
            self.allocated
                .store(after.allocated_bytes, Ordering::Relaxed);
            let current = Totals::delta(
                &self.totals.allocated,
                before.allocated_bytes,
                after.allocated_bytes,
            );
            self.totals.peak.fetch_max(current, Ordering::Relaxed);
        }
        if before.payload_bytes != after.payload_bytes {
            self.payload.store(after.payload_bytes, Ordering::Relaxed);
            Totals::delta(
                &self.totals.payload,
                before.payload_bytes,
                after.payload_bytes,
            );
        }
        if before.keys != after.keys {
            self.keys.store(after.keys, Ordering::Relaxed);
            Totals::delta(&self.totals.keys, before.keys, after.keys);
        }
    }
}

pub(crate) struct TableLock {
    inner: RwLock<Table>,
    accounting: Accounting,
}
impl TableLock {
    pub(super) fn new(totals: Arc<Totals>) -> Self {
        Self {
            inner: RwLock::new(Table::default()),
            accounting: Accounting::new(totals),
        }
    }
    pub(crate) fn read(&self) -> RwLockReadGuard<'_, Table> {
        self.inner.read()
    }
    #[cfg(test)]
    pub(crate) fn try_read(&self) -> Option<RwLockReadGuard<'_, Table>> {
        self.inner.try_read()
    }
    #[cfg(test)]
    pub(crate) fn try_upgradable_read(&self) -> Option<RwLockUpgradableReadGuard<'_, Table>> {
        self.inner.try_upgradable_read()
    }
    pub(crate) fn upgradable_read(&self) -> RwLockUpgradableReadGuard<'_, Table> {
        self.inner.upgradable_read()
    }
    pub(crate) fn is_locked_exclusive(&self) -> bool {
        self.inner.is_locked_exclusive()
    }
    pub(crate) fn write(&self) -> TableWrite<'_> {
        let guard = self.inner.write();
        TableWrite {
            guard,
            accounting: &self.accounting,
        }
    }
    pub(crate) fn try_write(&self) -> Option<TableWrite<'_>> {
        let guard = self.inner.try_write()?;
        Some(TableWrite {
            guard,
            accounting: &self.accounting,
        })
    }
    pub(super) fn get_mut(&mut self) -> TableEdit<'_> {
        let table = self.inner.get_mut();
        TableEdit {
            table,
            accounting: &self.accounting,
        }
    }
}
pub(crate) struct TableWrite<'a> {
    guard: RwLockWriteGuard<'a, Table>,
    accounting: &'a Accounting,
}
impl Deref for TableWrite<'_> {
    type Target = Table;
    fn deref(&self) -> &Table {
        &self.guard
    }
}
impl DerefMut for TableWrite<'_> {
    fn deref_mut(&mut self) -> &mut Table {
        &mut self.guard
    }
}
impl Drop for TableWrite<'_> {
    fn drop(&mut self) {
        self.accounting.publish(self.guard.memory_usage());
    }
}
pub(super) struct TableEdit<'a> {
    table: &'a mut Table,
    accounting: &'a Accounting,
}
impl Deref for TableEdit<'_> {
    type Target = Table;
    fn deref(&self) -> &Table {
        self.table
    }
}
impl DerefMut for TableEdit<'_> {
    fn deref_mut(&mut self) -> &mut Table {
        self.table
    }
}
impl Drop for TableEdit<'_> {
    fn drop(&mut self) {
        self.accounting.publish(self.table.memory_usage());
    }
}
