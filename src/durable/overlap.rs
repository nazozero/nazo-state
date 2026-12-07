//! Only overlapping unconditional permanent puts of an equal key can share a
//! flush. Conditional callbacks, readers, TTL and multikey operations still
//! serialize on the byte table guard. Each put keeps its own frame and result.
use super::*;
use parking_lot::{Condvar, Mutex, RwLockWriteGuard};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::{collections::VecDeque, sync::Arc};
type Reply = Arc<Mutex<Option<io::Result<Option<Vec<u8>>>>>>;
struct Put {
    key: Vec<u8>,
    value: Vec<u8>,
    frame: Vec<u8>,
}
struct Waiting {
    put: Put,
    reply: Reply,
}
struct Queue {
    active: bool,
    reserved: usize,
    entries: VecDeque<Waiting>,
}
pub(super) struct Lane {
    queue: Mutex<Queue>,
    wake: Condvar,
    slow: AtomicBool,
    // Scheduling hint only. Hash collisions and stale hints are harmless:
    // only Eq under the shard guard can admit another put into a batch.
    writer_hash: AtomicU64,
}

impl Lane {
    pub(super) fn new() -> Self {
        Self {
            queue: Mutex::new(Queue {
                active: false,
                reserved: 0,
                entries: VecDeque::new(),
            }),
            wake: Condvar::new(),
            slow: AtomicBool::new(false),
            writer_hash: AtomicU64::new(0),
        }
    }
}
// Reserve bounded capacity before preparing the byte frame outside the mutex.
struct Preparing<'a> {
    lane: &'a Lane,
    armed: bool,
}
impl<'a> Preparing<'a> {
    fn complete(mut self) -> parking_lot::MutexGuard<'a, Queue> {
        let mut q = self.lane.queue.lock();
        q.reserved -= 1;
        self.armed = false;
        q
    }
}
impl Drop for Preparing<'_> {
    fn drop(&mut self) {
        if self.armed {
            let mut q = self.lane.queue.lock();
            q.reserved -= 1;
            if q.reserved == 0 && q.entries.is_empty() && !q.active {
                self.lane.slow.store(false, Ordering::Release);
            }
            self.lane.wake.notify_all();
        }
    }
}
struct Lead<'a>(&'a Lane);
impl Drop for Lead<'_> {
    fn drop(&mut self) {
        let mut q = self.0.queue.lock();
        q.active = false;
        if q.reserved == 0 && q.entries.is_empty() {
            self.0.slow.store(false, Ordering::Release);
        }
        self.0.wake.notify_all();
    }
}
impl<const SYNC: bool> PersistentStore<SYNC> {
    pub(super) fn blind_put(
        &self,
        prefix: &crate::prefix::Prefix,
        key: Vec<u8>,
        value: Vec<u8>,
    ) -> io::Result<Option<Vec<u8>>> {
        self.healthy()?;
        let (hash, id) = self.inner.write_route(&key);
        let lane = &self.put_lanes[id];
        let native = self.inner.write_table(id);
        let direct = if lane.slow.load(Ordering::Acquire) {
            None
        } else {
            native.try_write().or_else(|| {
                // Distinct keys waiting for one shard cannot share this writer's flush.
                // Readers do not publish a writer hint; preserve concurrent preparation there.
                (native.is_locked_exclusive() && lane.writer_hash.load(Ordering::Relaxed) != hash)
                    .then(|| native.write())
            })
        };
        if let Some(mut table) = direct {
            lane.writer_hash.store(hash, Ordering::Relaxed);
            self.healthy()?;
            let (bucket, live) = table.predecessor(hash, &key);
            self.times()?;
            prefix.append_sync(&encode_put(&key, &value, Vec::new(), 0)?)?;
            let old = self
                .inner
                .publish_put(&mut table, hash, &key, value, bucket);
            drop(table);
            self.healthy()?;
            return Ok(detached_value(key.len(), if live { old } else { None }));
        }
        self.contended_put(prefix, (hash, id), key, value)
    }

    // Keep preparation, coordination, unwind handling and completion off the
    // much shorter direct-put path. Both paths use the same native shard guard.
    #[inline(never)]
    fn contended_put(
        &self,
        prefix: &crate::prefix::Prefix,
        (hash, id): (u64, usize),
        key: Vec<u8>,
        value: Vec<u8>,
    ) -> io::Result<Option<Vec<u8>>> {
        let lane = &self.put_lanes[id];
        let native = self.inner.write_table(id);
        let mut q = lane.queue.lock();
        while q.entries.len() + q.reserved >= crate::MAX_WRITE_KEYS {
            lane.wake.wait(&mut q);
        }
        self.healthy()?;
        lane.slow.store(true, Ordering::Release);
        // A follower serializes its own frame on its original thread. Do
        // not reserve or enqueue a journal ticket before preparation succeeds.
        q.reserved += 1;
        drop(q);
        let preparing = Preparing { lane, armed: true };
        self.times()?;
        let frame = encode_put(&key, &value, Vec::new(), 0)?;
        let reply = Arc::new(Mutex::new(None));
        let mut q = preparing.complete();
        q.entries.push_back(Waiting {
            put: Put { key, value, frame },
            reply: reply.clone(),
        });
        loop {
            let done = reply.lock().take();
            if let Some(res) = done {
                drop(q);
                self.healthy()?;
                return res;
            }
            if !q.active
                && q.entries
                    .front()
                    .is_some_and(|w| Arc::ptr_eq(&w.reply, &reply))
            {
                let first = q.entries.pop_front().unwrap().put;
                q.active = true;
                // Include the elected leader in the admission bound while it
                // waits for an unrelated native reader/writer to leave.
                q.reserved += 1;
                drop(q);
                let _lead = Lead(lane);
                let table = native.write();
                lane.writer_hash.store(hash, Ordering::Relaxed);
                let mut q = lane.queue.lock();
                q.reserved -= 1;
                let mut pending = std::mem::take(&mut q.entries);
                let held = pending.len();
                q.reserved += held;
                drop(q);
                let count = pending
                    .iter()
                    .take_while(|w| w.put.key == first.key)
                    .count();
                let others = pending.drain(..count).collect();
                // Unrelated keys retain their place in the bounded FIFO.
                if held != 0 {
                    let mut q = lane.queue.lock();
                    while let Some(w) = pending.pop_back() {
                        q.entries.push_front(w);
                    }
                    q.reserved -= held;
                    lane.wake.notify_all();
                }
                // The native guard now orders publication against all other
                // operations. The next coordinator may prepare its own group.
                drop(_lead);
                return self.commit_overlapping(prefix, lane, (hash, table), first, others);
            }
            lane.wake.wait(&mut q);
        }
    }

    fn commit_overlapping(
        &self,
        prefix: &crate::prefix::Prefix,
        lane: &Lane,
        locked: (u64, RwLockWriteGuard<'_, crate::byte_memory::Table>),
        first: Put,
        others: Vec<Waiting>,
    ) -> io::Result<Option<Vec<u8>>> {
        let (hash, mut table) = locked;
        let (bucket, live) = table.predecessor(hash, &first.key);
        let result = self.healthy().and_then(|()| {
            if others.is_empty() {
                prefix.append_sync(&first.frame)
            } else {
                prefix.append_group(
                    std::iter::once(first.frame.as_slice())
                        .chain(others.iter().map(|w| w.put.frame.as_slice())),
                )
            }
        });
        if let Err(e) = result {
            drop(table);
            for Waiting { reply, .. } in others {
                let error = e.raw_os_error().map_or_else(
                    || io::Error::new(e.kind(), e.to_string()),
                    io::Error::from_raw_os_error,
                );
                *reply.lock() = Some(Err(error));
            }
            // Deliver all outcomes before waking the waiting callers.
            {
                let _q = lane.queue.lock();
                lane.wake.notify_all();
            }
            return Err(e);
        }
        let Put {
            key,
            value: mut last,
            ..
        } = first;
        let mut replies = Vec::with_capacity(others.len());
        for Waiting { put, reply } in others {
            replies.push((reply, put.key, std::mem::replace(&mut last, put.value)));
        }
        let previous = self.inner.publish_put(&mut table, hash, &key, last, bucket);
        drop(table);
        for (reply, _key, previous) in replies {
            *reply.lock() = Some(Ok(Some(previous)));
        }
        {
            let _q = lane.queue.lock();
            lane.wake.notify_all();
        }
        self.healthy()?;
        Ok(detached_value(
            key.len(),
            if live { previous } else { None },
        ))
    }
}
