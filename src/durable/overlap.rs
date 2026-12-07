//! Only overlapping unconditional permanent puts of an equal key can share a
//! flush. Conditional callbacks, readers, TTL and multikey operations still
//! serialize on the native table guard. Each put keeps its own frame and result.
use super::*;
use parking_lot::{Condvar, Mutex, RwLockWriteGuard};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::{collections::VecDeque, sync::Arc};
type Reply<K, V> = Arc<Mutex<Option<(K, io::Result<Option<V>>, Option<V>)>>>;
struct Put<K, V> {
    key: K,
    value: V,
    frame: Vec<u8>,
}
struct Waiting<K, V> {
    put: Put<K, V>,
    reply: Reply<K, V>,
}
struct Queue<K, V> {
    active: bool,
    reserved: usize,
    entries: VecDeque<Waiting<K, V>>,
}
pub(super) struct Lane<K, V> {
    queue: Mutex<Queue<K, V>>,
    wake: Condvar,
    slow: AtomicBool,
    // Scheduling hint only. Hash collisions and stale hints are harmless:
    // only Eq under the native guard can admit another put into a batch.
    writer_hash: AtomicU64,
}

impl<K, V> Lane<K, V> {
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
// A stalled or panicking user serializer must never prevent someone else's
// durable write from returning. Reserve bounded capacity without holding the mutex.
struct Preparing<'a, K, V> {
    lane: &'a Lane<K, V>,
    armed: bool,
}
impl<'a, K, V> Preparing<'a, K, V> {
    fn complete(mut self) -> parking_lot::MutexGuard<'a, Queue<K, V>> {
        let mut q = self.lane.queue.lock();
        q.reserved -= 1;
        self.armed = false;
        q
    }
}
impl<K, V> Drop for Preparing<'_, K, V> {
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
struct Lead<'a, K, V>(&'a Lane<K, V>);
impl<K, V> Drop for Lead<'_, K, V> {
    fn drop(&mut self) {
        let mut q = self.0.queue.lock();
        q.active = false;
        if q.reserved == 0 && q.entries.is_empty() {
            self.0.slow.store(false, Ordering::Release);
        }
        self.0.wake.notify_all();
    }
}
impl<K: Eq + Hash + Serialize + DeserializeOwned, V: Serialize + DeserializeOwned, const SYNC: bool>
    PersistentStore<K, V, SYNC>
{
    pub(super) fn blind_put(
        &self,
        prefix: &crate::prefix::Prefix,
        key: K,
        value: V,
        encode: impl FnOnce(&K, &V) -> io::Result<Vec<u8>>,
    ) -> io::Result<Option<V>> {
        self.healthy()?;
        let (hash, id) = self.inner.write_route(&key);
        let lane = &self.put_lanes[id];
        let native = &self.inner.shards[id].0;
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
        if let Some(table) = direct {
            lane.writer_hash.store(hash, Ordering::Relaxed);
            let (_, old) = self.inner.mutate_locked(
                key,
                hash,
                table,
                || self.healthy(),
                |_| (Change::set(value), ()),
                |key, change| {
                    let Change::Put { value, .. } = change else {
                        unreachable!()
                    };
                    self.times()?;
                    prefix.append_sync(&encode(key, value)?)
                },
            )?;
            self.healthy()?;
            return Ok(old);
        }
        self.contended_put(prefix, (hash, id), key, value, encode)
    }

    // Keep preparation, coordination, unwind handling and completion off the
    // much shorter direct-put path. Both paths use the same native shard guard.
    #[inline(never)]
    fn contended_put(
        &self,
        prefix: &crate::prefix::Prefix,
        (hash, id): (u64, usize),
        key: K,
        value: V,
        encode: impl FnOnce(&K, &V) -> io::Result<Vec<u8>>,
    ) -> io::Result<Option<V>> {
        let lane = &self.put_lanes[id];
        let native = &self.inner.shards[id].0;
        let mut q = lane.queue.lock();
        while q.entries.len() + q.reserved >= crate::MAX_WRITE_KEYS {
            lane.wake.wait(&mut q);
        }
        self.healthy()?;
        lane.slow.store(true, Ordering::Release);
        // A follower serializes its own objects on its original thread. Do
        // not reserve or enqueue a journal ticket before preparation succeeds.
        q.reserved += 1;
        drop(q);
        let preparing = Preparing { lane, armed: true };
        self.times()?;
        let frame = encode(&key, &value)?;
        let reply = Arc::new(Mutex::new(None));
        let mut q = preparing.complete();
        q.entries.push_back(Waiting {
            put: Put { key, value, frame },
            reply: reply.clone(),
        });
        loop {
            let done = reply.lock().take();
            if let Some((retired_key, res, discarded)) = done {
                drop(q);
                drop(retired_key);
                drop(discarded);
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
                // Eq belongs to the application. Keep every peer owned by the queue
                // until both the lookup and selection have returned normally.
                let selection = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let index = table
                        .entries
                        .find_bucket_index(hash, |r| r.key == first.key);
                    let count = pending
                        .iter()
                        .take_while(|w| w.put.key == first.key)
                        .count();
                    (index, count)
                }));
                let count = selection.as_ref().map_or(0, |(_, n)| *n);
                let others = pending.drain(..count).collect();
                // Preserve FIFO order for collisions and unrelated keys. No
                // user's Hash, Eq, Serialize or Drop runs under the queue lock.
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
                let index = match selection {
                    Ok((index, _)) => index,
                    Err(payload) => {
                        drop(table);
                        std::panic::resume_unwind(payload)
                    }
                };
                return self.commit_overlapping(prefix, lane, (hash, table), index, first, others);
            }
            lane.wake.wait(&mut q);
        }
    }

    fn commit_overlapping(
        &self,
        prefix: &crate::prefix::Prefix,
        lane: &Lane<K, V>,
        locked: (u64, RwLockWriteGuard<'_, crate::store::Table<K, V>>),
        index: Option<usize>,
        first: Put<K, V>,
        others: Vec<Waiting<K, V>>,
    ) -> io::Result<Option<V>> {
        let (hash, mut table) = locked;
        let live = index.is_some_and(|i| table.entries.get_bucket(i).unwrap().live(table.metadata));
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
            for Waiting { put, reply } in others {
                let error = e.raw_os_error().map_or_else(
                    || io::Error::new(e.kind(), e.to_string()),
                    io::Error::from_raw_os_error,
                );
                *reply.lock() = Some((put.key, Err(error), Some(put.value)));
            }
            // Deliver all outcomes before an arbitrary user destructor runs.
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
        let (retired_key, previous) = if let Some(i) = index {
            let entry = table.entries.get_bucket_mut(i).unwrap();
            entry.deadline = crate::physical::time::NativeDeadline::PERMANENT;
            (Some(key), Some(std::mem::replace(&mut entry.value, last)))
        } else {
            table.entries.insert_unique(
                hash,
                crate::store::Record {
                    hash,
                    key,
                    value: last,
                    deadline: crate::physical::time::NativeDeadline::PERMANENT,
                },
                |r| r.hash,
            );
            (None, None)
        };
        drop(table);
        for (reply, key, previous) in replies {
            *reply.lock() = Some((key, Ok(Some(previous)), None));
        }
        {
            let _q = lane.queue.lock();
            lane.wake.notify_all();
        }
        drop(retired_key);
        self.healthy()?;
        if live {
            Ok(previous)
        } else {
            drop(previous);
            Ok(None)
        }
    }
}
