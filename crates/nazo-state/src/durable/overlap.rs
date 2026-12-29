//! Overlapping unconditional permanent puts can share a flush under one shard guard. Conditional callbacks, readers, TTL and multikey operations still
//! serialize on the byte table guard. Each put keeps its own frame and result.
use super::*;
use parking_lot::{Condvar, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::{collections::VecDeque, sync::Arc};
#[cfg(all(test, not(feature = "search")))]
#[path = "../../tests/unit/durable/overlap/admission_tests.rs"]
mod admission_tests;
type Reply = Arc<Mutex<Option<io::Result<()>>>>;
#[derive(Default)]
struct Put {
    frame: Vec<u8>,
    hash: u64,
    key_len: usize,
    value_len: usize,
    // Only reduced builds distinguish the Native contract from physical
    // restoration. These bits travel with an already prepared queued frame.
    #[cfg(not(feature = "search"))]
    native: bool,
    #[cfg(not(feature = "search"))]
    catalog: bool,
    #[cfg(not(feature = "search"))]
    subexpiry: bool,
}
impl Put {
    fn fields<'a>(&self, frame: &'a [u8]) -> (&'a [u8], &'a [u8]) {
        super::wire::put_fields(frame, self.key_len, self.value_len)
    }
}
struct Waiting {
    put: Put,
    reply: Reply,
}
// Extracted waiters no longer belong to Queue. Keep their reply cells
// reachable until each result is installed, including an unwinding writer.
struct Followers<'a, const SYNC: bool> {
    lane: &'a Lane,
    journal: &'a Committer<SYNC>,
    entries: Vec<Waiting>,
    armed: bool,
}
impl<const SYNC: bool> Drop for Followers<'_, SYNC> {
    fn drop(&mut self) {
        if self.armed {
            self.journal.fence();
            for waiter in &self.entries {
                *waiter.reply.lock() = Some(Err(io::ErrorKind::Other.into()));
            }
        }
        if !self.entries.is_empty() {
            let _queue = self.lane.queue.lock();
            self.lane.wake.notify_all();
        }
    }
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
    pub(super) fn original_put(
        &self,
        key: &[u8],
        value: &[u8],
        mut frame: Vec<u8>,
        #[cfg(not(feature = "search"))] native_request: bool,
        #[cfg(not(feature = "search"))] subexpiry: bool,
    ) -> io::Result<()> {
        let (hash, id) = self.inner.write_route(key);
        let native = self.inner.write_table(id);
        let slot = &self.put_lanes[id];
        let direct = if slot
            .get()
            .is_some_and(|lane| lane.slow.load(Ordering::Acquire))
        {
            None
        } else {
            native.try_write()
        };
        if direct.is_none()
            && let Some(_slot) = self.journal.try_group_slot()
        {
            let lane = slot.get_or_init(|| Box::new(Lane::new()));
            return self.contended_put(
                lane,
                id,
                Put {
                    frame,
                    hash,
                    key_len: key.len(),
                    value_len: value.len(),
                    #[cfg(not(feature = "search"))]
                    native: native_request,
                    #[cfg(not(feature = "search"))]
                    catalog: key == crate::native::catalog::SEARCH,
                    #[cfg(not(feature = "search"))]
                    subexpiry,
                },
            );
        }
        // A full coordinator never delays admission to an unrelated shard.
        let mut table = direct.unwrap_or_else(|| native.write());
        #[cfg(feature = "search")]
        if self.search_cache().matches(key) {
            drop(table);
            return crate::native::search::order::borrowed_update(self, key, |_| {
                (Change::set(value), ())
            });
        }
        #[cfg(not(feature = "search"))]
        if native_request && self.opaque_search_catalog() {
            crate::native::catalog::put(true, key, table.read_at(hash, key, Instant::now), value)?;
        }
        #[cfg(not(feature = "search"))]
        if subexpiry {
            self.native_expiry_note(key);
        }
        let protected = table.protected_at(hash, key, Instant::now());
        if protected {
            set_put_frame_metadata(&mut frame, true);
            crate::journal::seal_frame(&mut frame);
        }
        self.journal.append_framed(frame)?;
        let old = self.inner.publish_borrowed(&mut table, hash, key, value);
        if protected {
            table.overwrite_metadata(hash, key, true);
        }
        drop(table);
        drop(old);
        self.healthy()
    }

    #[inline(never)]
    fn contended_put(&self, lane: &Lane, id: usize, put: Put) -> io::Result<()> {
        let native = self.inner.write_table(id);
        let reply = Arc::new(Mutex::new(None));
        let mut q = lane.queue.lock();
        while q.entries.len() + q.reserved >= crate::MAX_WRITE_KEYS {
            lane.wake.wait(&mut q);
        }
        self.healthy()?;
        lane.slow.store(true, Ordering::Release);
        q.entries.push_back(Waiting {
            put,
            reply: reply.clone(),
        });
        #[cfg(all(test, not(feature = "search")))]
        {
            // The notification observes a real queue entry. Do not hold the
            // queue mutex while a deterministic test schedules its next writer.
            drop(q);
            crate::native::admission_test_hook::run(
                crate::native::admission_test_hook::Point::Queued,
            );
            q = lane.queue.lock();
        }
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
                let mut q = lane.queue.lock();
                q.reserved -= 1;
                let pending = std::mem::take(&mut q.entries);
                let held = pending.len();
                q.reserved += held;
                drop(q);
                // Every entry in this lane belongs to the guarded shard.
                let others: Vec<_> = pending.into();
                if held != 0 {
                    let mut q = lane.queue.lock();
                    q.reserved -= held;
                    lane.wake.notify_all();
                }
                // The native guard now orders publication against all other
                // operations. The next coordinator may prepare its own group.
                drop(_lead);
                return self.commit_overlapping(lane, table, first, others);
            }
            lane.wake.wait(&mut q);
        }
    }

    fn commit_overlapping(
        &self,
        lane: &Lane,
        locked: crate::byte_memory::TableWrite<'_>,
        mut first: Put,
        others: Vec<Waiting>,
    ) -> io::Result<()> {
        #[cfg(not(feature = "search"))]
        if std::iter::once(&first)
            .chain(others.iter().map(|w| &w.put))
            .any(|put| put.native)
            && (self.opaque_search_catalog()
                || std::iter::once(&first)
                    .chain(others.iter().map(|w| &w.put))
                    .any(|put| put.catalog))
        {
            return self.commit_opaque_overlapping(lane, locked, first, others);
        }
        let mut table = locked;
        #[cfg(feature = "search")]
        if self.search_cache().generation() != 0
            && std::iter::once(&first)
                .chain(others.iter().map(|w| &w.put))
                .any(|put| self.search_cache().matches(put.fields(&put.frame).0))
        {
            // Schema publication uses every shard guard. Admission here closes
            // the race with a schema created while these puts were queued.
            drop(table);
            return self.commit_indexed_overlapping(lane, first, others);
        }
        let mut followers = Followers {
            lane,
            journal: &self.journal,
            entries: others,
            armed: true,
        };
        #[cfg(all(test, not(feature = "search")))]
        crate::native::admission_test_hook::run(
            crate::native::admission_test_hook::Point::BeforeAppend,
        );
        self.healthy()?;
        let others = &mut followers.entries;
        let now = Instant::now();
        let prepare = |put: &mut Put| {
            let key = put.fields(&put.frame).0;
            #[cfg(not(feature = "search"))]
            if put.subexpiry {
                self.native_expiry_note(key);
            }
            let protected = table.protected_at(put.hash, key, now);
            if protected {
                set_put_frame_metadata(&mut put.frame, true);
                crate::journal::seal_frame(&mut put.frame);
            }
            protected
        };
        let protected = prepare(&mut first);
        let key = first.fields(&first.frame).0;
        let mut mixed = false;
        for waiter in others.iter_mut() {
            let put = &mut waiter.put;
            prepare(put);
            mixed |= put.hash != first.hash || put.fields(&put.frame).0 != key;
        }
        if mixed {
            let frames: Arc<[Vec<u8>]> = std::iter::once(std::mem::take(&mut first.frame))
                .chain(others.iter_mut().map(|w| std::mem::take(&mut w.put.frame)))
                .collect();
            self.journal.append_shared_framed(frames.clone())?;
            let mut retired = Vec::new();
            let mut rows = std::iter::once(&first)
                .chain(others.iter().map(|w| &w.put))
                .zip(frames.iter())
                .map(|(put, frame)| {
                    let (key, value) = put.fields(frame);
                    (put.hash, key, value, *frame.last().unwrap() != 0)
                })
                .peekable();
            while let Some((hash, key, value, protected)) = rows.next() {
                if rows.peek().is_some_and(|row| row.1 == key) {
                    continue;
                }
                if let Some(old) = self.inner.publish_borrowed(&mut table, hash, key, value) {
                    retired.push(old);
                }
                if protected {
                    table.overwrite_metadata(hash, key, true);
                }
            }
            drop(table);
        } else {
            let hash = first.hash;
            let last = others.last().map_or(&first, |w| &w.put);
            let (key, value) = last.fields(&last.frame);
            let bucket = table.find(hash, key);
            let (key, value) = (key.to_vec(), value.to_vec());
            let result = if others.is_empty() {
                self.journal.append_framed(first.frame)
            } else {
                self.journal.append_frames_framed(
                    std::iter::once(first.frame)
                        .chain(others.iter_mut().map(|w| std::mem::take(&mut w.put.frame)))
                        .collect(),
                )
            };
            if let Err(e) = result {
                for Waiting { reply, .. } in others.iter() {
                    let error = e.raw_os_error().map_or_else(
                        || io::Error::new(e.kind(), e.to_string()),
                        io::Error::from_raw_os_error,
                    );
                    *reply.lock() = Some(Err(error));
                }
                followers.armed = false;
                drop(table);
                return Err(e);
            }
            let previous = self
                .inner
                .publish_put(&mut table, hash, &key, value, bucket);
            if protected {
                table.overwrite_metadata(hash, &key, true);
            }
            drop(table);
            drop(previous);
        }
        for waiter in others.iter() {
            *waiter.reply.lock() = Some(Ok(()));
        }
        followers.armed = false;
        drop(followers);
        self.healthy()
    }

    #[cfg(not(feature = "search"))]
    fn commit_opaque_overlapping(
        &self,
        lane: &Lane,
        locked: crate::byte_memory::TableWrite<'_>,
        mut first: Put,
        others: Vec<Waiting>,
    ) -> io::Result<()> {
        // Keep every reply reachable until its result is installed, including
        // a promoted first writer. An expected rejection never triggers a fence;
        // an unwind while accepted frames are committing still fences all.
        let mut followers = Followers {
            lane,
            journal: &self.journal,
            entries: others,
            armed: true,
        };
        let decisions = {
            let mut present = self.opaque_search_catalog();
            let now = Instant::now();
            let mut previous = std::collections::BTreeMap::new();
            let mut decisions = Vec::with_capacity(followers.entries.len() + 1);
            for put in std::iter::once(&first).chain(followers.entries.iter().map(|w| &w.put)) {
                let (key, value) = put.fields(&put.frame);
                let error = if put.native && present {
                    let old = previous
                        .get(key)
                        .copied()
                        .or_else(|| locked.read_at(put.hash, key, || now));
                    crate::native::catalog::put(true, key, old, value).err()
                } else {
                    None
                };
                if error.is_none() {
                    previous.insert(key, value);
                    present |= put.catalog;
                }
                decisions.push(error);
            }
            decisions
        };
        // Retain the original reply owners until the accepted subgroup has
        // committed. Rejections may depend on a preceding physical Put, so
        // they must not acknowledge its virtual value before that commit.
        let mut decisions = decisions.into_iter();
        let first_error = decisions.next().unwrap();
        let mut admitted = Vec::with_capacity(followers.entries.len());
        for (waiter, error) in followers.entries.iter_mut().zip(decisions.as_slice()) {
            if error.is_none() {
                let mut put = std::mem::take(&mut waiter.put);
                // Re-enter the original exact-frame batching body with an
                // already admitted group, under the same source guard.
                put.native = false;
                admitted.push(Waiting {
                    put,
                    reply: waiter.reply.clone(),
                });
            }
        }
        let result = if let Some(error) = first_error {
            if !admitted.is_empty() {
                let promoted = admitted.remove(0);
                let result = self.commit_overlapping(lane, locked, promoted.put, admitted);
                *promoted.reply.lock() = Some(result);
            } else {
                drop(locked);
            }
            self.healthy().and(Err(error))
        } else {
            first.native = false;
            self.commit_overlapping(lane, locked, first, admitted)
        };
        for (waiter, error) in followers.entries.iter().zip(decisions) {
            if let Some(error) = error {
                *waiter.reply.lock() = Some(Err(error));
            }
        }
        followers.armed = false;
        result
    }

    #[cfg(feature = "search")]
    fn commit_indexed_overlapping(
        &self,
        lane: &Lane,
        first: Put,
        others: Vec<Waiting>,
    ) -> io::Result<()> {
        let mut followers = Followers {
            lane,
            journal: &self.journal,
            entries: others,
            armed: true,
        };
        let put = |put: &Put| {
            let (key, value) = put.fields(&put.frame);
            crate::native::search::order::borrowed_update(self, key, |_| (Change::set(value), ()))
        };
        let result = (|| {
            put(&first)?;
            for waiter in &followers.entries {
                put(&waiter.put)?;
                *waiter.reply.lock() = Some(Ok(()));
            }
            Ok::<_, io::Error>(())
        })();
        if let Err(error) = &result {
            for waiter in &followers.entries {
                let mut reply = waiter.reply.lock();
                if reply.is_none() {
                    *reply = Some(Err(io::Error::new(error.kind(), error.to_string())));
                }
            }
        }
        followers.armed = false;
        result
    }
}
