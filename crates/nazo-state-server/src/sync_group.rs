//! Natural batching for concurrent, unconditional replacements of one live
//! key. Every write keeps its own ordinary frame and ACK follows the barrier.
use nazo_state::PersistentStore;
use std::{
    cell::Cell,
    collections::hash_map::RandomState,
    hash::BuildHasher,
    io,
    sync::{
        Condvar, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
};

const FOLLOWERS: usize = 16;
#[derive(Default)]
struct Batch {
    key: Vec<u8>,
    pending: Vec<(Vec<u8>, crate::client::tracking::Origin)>,
    active: bool,
    failed: bool,
    issued: u64,
    completed: u64,
}

// Scoped service threads own one reactor each. A caller outside a worker
// falls back to exact admission.
thread_local! { static WORKER: Cell<Option<usize>> = const { Cell::new(None) }; }

pub(super) fn bind_worker(index: usize) {
    WORKER.set(Some(index));
}

pub(super) struct SyncGroup {
    hash: RandomState,
    last_keys: Box<[AtomicU64]>,
    active_key: AtomicU64,
    state: Mutex<Batch>,
    ready: Condvar,
}

impl SyncGroup {
    pub(super) fn new(workers: usize) -> Self {
        Self {
            hash: RandomState::new(),
            last_keys: (0..workers).map(|_| AtomicU64::new(0)).collect(),
            active_key: AtomicU64::new(0),
            state: Mutex::default(),
            ready: Condvar::new(),
        }
    }
}

impl SyncGroup {
    // New routes use exact admission, allowing the very first concurrent
    // puts to batch. A repeat by a sole observed writer needs no group.
    // Other workers may change keys at any time: the direct insert still
    // takes the store lock and obeys the same durable publication contract.
    fn private_repeat(&self, worker: usize, hint: u64) -> bool {
        let Some(own) = self.last_keys.get(worker) else {
            return false;
        };
        if own.load(Relaxed) != hint {
            own.store(hint, Relaxed);
            return false;
        }
        !self
            .last_keys
            .iter()
            .enumerate()
            .any(|(i, other)| i != worker && other.load(Relaxed) == hint)
    }

    pub(super) fn put<const SYNC: bool>(
        &self,
        db: &PersistentStore<SYNC>,
        key: &[u8],
        value: &[u8],
    ) -> io::Result<()> {
        let put = || db.put(key, value, None);
        let hash = self.hash.hash_one(key);
        let hint = hash | 1;
        if let Some(worker) = WORKER.get()
            && self.private_repeat(worker, hint)
        {
            return put();
        }
        let active = self.active_key.load(Relaxed);
        if active != 0 && active != hint {
            return put();
        }
        let mut batch = self.state.lock().map_err(|_| group_failed())?;
        if batch.failed {
            return Err(group_failed());
        }
        if batch.active || !batch.pending.is_empty() {
            // A matching hint merely gets this far. Never coalesce different
            // keys, regardless of when the advisory hint was observed.
            if batch.key != key || batch.pending.len() == FOLLOWERS {
                drop(batch);
                return put();
            }
        } else {
            batch.key.clear();
            batch.key.extend_from_slice(key);
            self.active_key.store(hint, Relaxed);
            batch.active = true;
            let through = batch.issued;
            drop(batch);
            let leader = Leader(self, false);
            let result = put();
            crate::client::tracking::flush_broadcast();
            return leader.finish(result, through);
        }
        let ticket = batch.issued.checked_add(1).ok_or_else(group_failed)?;
        batch
            .pending
            .push((value.to_vec(), crate::client::tracking::origin()));
        batch.issued = ticket;

        loop {
            if batch.completed >= ticket {
                return Ok(());
            }
            if batch.failed {
                return Err(group_failed());
            }
            if !batch.active {
                let through = batch.issued;
                let mut values = std::mem::take(&mut batch.pending);
                batch.active = true;
                drop(batch);
                let leader = Leader(self, false);
                let key = key.to_vec();
                let origin = crate::client::tracking::Origin {
                    first: values.first().unwrap().1.first,
                    last: values.last().unwrap().1.last,
                };
                let _origin = crate::client::tracking::origins(origin);
                let result = if values.len() == 1 {
                    db.put(&key, &values.pop().unwrap().0, None)
                } else {
                    db.sync_independent_puts(
                        key,
                        values.into_iter().map(|(value, _)| value).collect(),
                    )
                };
                crate::client::tracking::flush_broadcast();
                return leader.finish(result, through);
            }
            batch = self.ready.wait(batch).map_err(|_| group_failed())?;
        }
    }
}

fn group_failed() -> io::Error {
    io::Error::other("ordered group failed")
}

struct Leader<'a>(&'a SyncGroup, bool);

impl Leader<'_> {
    fn finish(mut self, result: io::Result<()>, completed: u64) -> io::Result<()> {
        let mut batch = self.0.state.lock().map_err(|_| group_failed())?;
        batch.active = false;
        if result.is_ok() {
            batch.completed = completed;
        } else {
            batch.failed = true;
            batch.pending.clear();
        }
        if batch.pending.is_empty() {
            self.0.active_key.store(0, Relaxed);
        }
        self.1 = true;
        drop(batch);
        self.0.ready.notify_all();
        result
    }
}

impl Drop for Leader<'_> {
    fn drop(&mut self) {
        if !self.1 {
            let mut batch = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
            batch.active = false;
            batch.failed = true;
            batch.pending.clear();
            self.0.active_key.store(0, Relaxed);
            drop(batch);
            self.0.ready.notify_all();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_private_repeat_bypasses_admission() {
        let group = SyncGroup::new(2);
        assert!(!group.private_repeat(0, 5));
        assert!(group.private_repeat(0, 5));
        assert!(!group.private_repeat(1, 7));
        assert!(group.private_repeat(1, 7));
        assert!(!group.private_repeat(1, 5));
        assert!(!group.private_repeat(0, 5));
        assert!(!group.private_repeat(1, 5));
        assert!(!group.private_repeat(0, 9));
        assert!(group.private_repeat(1, 5));
        assert!(!group.private_repeat(2, 5));
    }
}
