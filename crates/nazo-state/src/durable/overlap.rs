//! Overlapping unconditional permanent puts can share a flush under one shard guard. Conditional callbacks, readers, TTL and multikey operations still
//! serialize on the byte table guard. Each put keeps its own frame and result.
use super::*;
use parking_lot::{Condvar, Mutex};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::{collections::VecDeque, sync::Arc};
#[cfg(all(test, not(feature = "search")))]
#[path = "../../tests/unit/durable/overlap/admission_tests.rs"]
mod admission_tests;
type Reply = Arc<Mutex<Option<io::Result<Option<Vec<u8>>>>>>;
struct Put {
    // Borrowed ordinary puts already own their serialized frame. Only the
    // last row in an overlapping group needs an allocation for publication.
    owned: Option<(Vec<u8>, Vec<u8>)>,
    frame: Vec<u8>,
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
    fn fields(&self) -> io::Result<(&[u8], &[u8])> {
        if let Some((key, value)) = &self.owned {
            return Ok((key, value));
        }
        Self::frame_fields(&self.frame)
    }

    fn frame_fields(frame: &[u8]) -> io::Result<(&[u8], &[u8])> {
        let (count, body) = postcard::take_from_bytes::<usize>(frame).map_err(codec_error)?;
        let op: Operation<&[u8], &[u8]> = postcard::from_bytes(body).map_err(codec_error)?;
        match op {
            Operation::Put {
                key,
                value,
                expires_at: None,
                ..
            } if count == 1 => Ok((key, value)),
            _ => Err(invalid("unexpected blind put frame")),
        }
    }

    fn take_row(&mut self) -> io::Result<(Vec<u8>, Vec<u8>)> {
        if let Some(row) = self.owned.take() {
            return Ok(row);
        }
        let (key, value) = self.fields()?;
        Ok((key.to_vec(), value.to_vec()))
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
    // The extent path uses this hint to avoid waiting to batch distinct keys.
    writer_hint: AtomicU64,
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
            writer_hint: AtomicU64::new(0),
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
    pub(super) fn original_put(
        &self,
        original: &crate::commit::Committer<SYNC>,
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
            && let Some(_slot) = original.try_group_slot()
        {
            let lane = slot.get_or_init(|| Box::new(Lane::new()));
            let preparing = self.reserve_put(lane)?;
            return self
                .contended_put(preparing, (hash, id), || {
                    Ok(Put {
                        owned: None,
                        frame,
                        #[cfg(not(feature = "search"))]
                        native: native_request,
                        #[cfg(not(feature = "search"))]
                        catalog: key == crate::native::catalog::SEARCH,
                        #[cfg(not(feature = "search"))]
                        subexpiry,
                    })
                })
                .map(drop);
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
        set_put_frame_metadata(&mut frame, protected);
        self.journal.append(frame)?;
        let old = self.inner.publish_borrowed(&mut table, hash, key, value);
        if protected {
            table.overwrite_metadata(hash, key, true);
        }
        drop(table);
        drop(old);
        self.healthy()
    }

    pub(super) fn blind_put(
        &self,
        prefix: &crate::prefix::Prefix,
        key: Vec<u8>,
        value: Vec<u8>,
    ) -> io::Result<Option<Vec<u8>>> {
        self.healthy()?;
        let (hash, id) = self.inner.write_route(&key);
        let lane = self.put_lanes[id].get_or_init(|| Box::new(Lane::new()));
        let native = self.inner.write_table(id);
        let direct = if lane.slow.load(Ordering::Acquire) {
            None
        } else {
            native.try_write().or_else(|| {
                // Distinct keys waiting for one shard cannot share this writer's flush.
                // Readers do not publish a writer hint; preserve concurrent preparation there.
                (native.is_locked_exclusive() && lane.writer_hint.load(Ordering::Relaxed) != hash)
                    .then(|| native.write())
            })
        };
        let Some(mut table) = direct else {
            let preparing = self.reserve_put(lane)?;
            return self.contended_put(preparing, (hash, id), || {
                self.times()?;
                let frame = encode_put(&key, &value, Vec::new(), 0)?;
                #[cfg(not(feature = "search"))]
                let catalog = key.as_slice() == crate::native::catalog::SEARCH;
                Ok(Put {
                    owned: Some((key, value)),
                    frame,
                    #[cfg(not(feature = "search"))]
                    native: false,
                    #[cfg(not(feature = "search"))]
                    catalog,
                    #[cfg(not(feature = "search"))]
                    subexpiry: false,
                })
            });
        };
        #[cfg(feature = "search")]
        if self.search_cache().matches(&key) {
            drop(table);
            return crate::native::search::order::update(
                self,
                &key,
                crate::native::WriteIntent::All,
                |entry| (Change::set(value), entry.map(|entry| entry.value.to_vec())),
            );
        }
        lane.writer_hint.store(hash, Ordering::Relaxed);
        self.healthy()?;
        let (bucket, live) = table.predecessor(hash, &key);
        self.times()?;
        let protected = table.protected_at(hash, &key, Instant::now());
        let mut frame = encode_put(&key, &value, Vec::new(), 0)?;
        set_put_frame_metadata(&mut frame, protected);
        prefix.append_sync(&frame)?;
        let old = self
            .inner
            .publish_put(&mut table, hash, &key, value, bucket);
        if protected {
            table.overwrite_metadata(hash, &key, true);
        }
        drop(table);
        self.healthy()?;
        Ok(detached_value(
            key.len(),
            if live {
                old.map(|value| value.detached(key.len()))
            } else {
                None
            },
        ))
    }

    fn reserve_put<'a>(&self, lane: &'a Lane) -> io::Result<Preparing<'a>> {
        let mut q = lane.queue.lock();
        while q.entries.len() + q.reserved >= crate::MAX_WRITE_KEYS {
            lane.wake.wait(&mut q);
        }
        self.healthy()?;
        lane.slow.store(true, Ordering::Release);
        q.reserved += 1;
        Ok(Preparing { lane, armed: true })
    }

    // Keep preparation, coordination, unwind handling and completion off the
    // much shorter direct-put path. Both paths use the same native shard guard.
    #[inline(never)]
    fn contended_put(
        &self,
        preparing: Preparing<'_>,
        (hash, id): (u64, usize),
        prepare: impl FnOnce() -> io::Result<Put>,
    ) -> io::Result<Option<Vec<u8>>> {
        let native = self.inner.write_table(id);
        let lane = preparing.lane;
        let put = prepare()?;
        let reply = Arc::new(Mutex::new(None));
        let mut q = preparing.complete();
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
                if matches!(self.journal, Committer::Parallel(_)) {
                    lane.writer_hint.store(hash, Ordering::Relaxed);
                }
                let mut q = lane.queue.lock();
                q.reserved -= 1;
                let mut pending = std::mem::take(&mut q.entries);
                let held = pending.len();
                q.reserved += held;
                drop(q);
                let count = if matches!(self.journal, Committer::Original(_)) {
                    // Every entry in this lane belongs to the guarded shard.
                    held
                } else {
                    first.fields().map_or(0, |(key, _)| {
                        pending
                            .iter()
                            .take_while(|w| w.put.fields().is_ok_and(|(other, _)| other == key))
                            .count()
                    })
                };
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
                return self.commit_overlapping(lane, (hash, table), first, others);
            }
            lane.wake.wait(&mut q);
        }
    }

    fn commit_overlapping(
        &self,
        lane: &Lane,
        locked: (u64, crate::byte_memory::TableWrite<'_>),
        mut first: Put,
        others: Vec<Waiting>,
    ) -> io::Result<Option<Vec<u8>>> {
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
        let (hash, mut table) = locked;
        #[cfg(feature = "search")]
        if self.search_cache().generation() != 0
            && std::iter::once(&first)
                .chain(others.iter().map(|w| &w.put))
                .any(|put| {
                    put.fields()
                        .is_ok_and(|(key, _)| self.search_cache().matches(key))
                })
        {
            // Schema publication uses every shard guard. Admission here closes
            // the race with a schema created while these puts were queued.
            drop(table);
            return self.commit_indexed_overlapping(lane, first, others);
        }
        let needs_predecessor = first.owned.is_some();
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
        let others = &mut followers.entries;
        let now = Instant::now();
        for put in std::iter::once(&mut first).chain(others.iter_mut().map(|w| &mut w.put)) {
            let (key, _) = put.fields()?;
            #[cfg(not(feature = "search"))]
            if put.subexpiry {
                self.native_expiry_note(key);
            }
            let (hash, _) = self.inner.write_route(key);
            let protected = table.protected_at(hash, key, now);
            set_put_frame_metadata(&mut put.frame, protected);
        }
        if let Committer::Original(journal) = &self.journal
            && !others.is_empty()
            && first.fields().is_ok_and(|(key, _)| {
                others
                    .iter()
                    .any(|w| w.put.fields().is_ok_and(|(other, _)| other != key))
            })
        {
            let frames: Arc<[Vec<u8>]> = std::iter::once(std::mem::take(&mut first.frame))
                .chain(others.iter_mut().map(|w| std::mem::take(&mut w.put.frame)))
                .collect();
            let mut retired = Vec::new();
            let result = journal.append_shared(frames.clone()).and_then(|()| {
                let mut previous: Option<(&[u8], &[u8])> = None;
                let mut publish = |key: &[u8], value: &[u8]| {
                    let (hash, _) = self.inner.write_route(key);
                    let protected = table.protected_at(hash, key, now);
                    if let Some(old) = self.inner.publish_borrowed(&mut table, hash, key, value) {
                        retired.push(old);
                    }
                    if protected {
                        table.overwrite_metadata(hash, key, true);
                    }
                };
                for frame in frames.iter() {
                    let current = Put::frame_fields(frame)?;
                    if let Some((key, value)) = previous.replace(current)
                        && key != current.0
                    {
                        publish(key, value);
                    }
                }
                if let Some((key, value)) = previous {
                    publish(key, value);
                }
                Ok(())
            });
            // Followers fences on error or unwind, including any internal
            // decode failure after synchronization.
            result?;
            for waiter in others.iter() {
                *waiter.reply.lock() = Some(Ok(None));
            }
            followers.armed = false;
            drop(table);
            drop(followers);
            return self.healthy().map(|()| None);
        }
        let result = self.healthy().and_then(|()| {
            let last = others.last_mut().map_or(&mut first, |w| &mut w.put);
            let (key, value) = last.take_row()?;
            let (bucket, live) = table.predecessor(hash, &key);
            let protected = table.protected_at(hash, &key, now);
            if others.is_empty() {
                self.journal.append(std::mem::take(&mut first.frame))?;
            } else {
                match &self.journal {
                    Committer::Original(original) => original.append_frames(
                        std::iter::once(std::mem::take(&mut first.frame))
                            .chain(others.iter_mut().map(|w| std::mem::take(&mut w.put.frame)))
                            .collect(),
                    ),
                    Committer::Parallel(prefix) => prefix.append_group(
                        std::iter::once(first.frame.as_slice())
                            .chain(others.iter().map(|w| w.put.frame.as_slice())),
                    ),
                }?;
            }
            Ok((key, value, bucket, live, protected))
        });
        let (key, value, bucket, live, protected) = match result {
            Ok(row) => row,
            Err(e) => {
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
        };
        let previous = self
            .inner
            .publish_put(&mut table, hash, &key, value, bucket);
        if protected {
            table.overwrite_metadata(hash, &key, true);
        }
        let mut prior = first.owned.as_mut().map(|(_, value)| std::mem::take(value));
        for waiter in others.iter_mut() {
            *waiter.reply.lock() = Some(Ok(prior));
            prior = waiter
                .put
                .owned
                .as_mut()
                .map(|(_, value)| std::mem::take(value));
        }
        followers.armed = false;
        drop(table);
        drop(followers);
        self.healthy()?;
        Ok(detached_value(
            key.len(),
            if needs_predecessor && live {
                previous.map(|value| value.detached(key.len()))
            } else {
                None
            },
        ))
    }

    #[cfg(not(feature = "search"))]
    fn commit_opaque_overlapping(
        &self,
        lane: &Lane,
        locked: (u64, crate::byte_memory::TableWrite<'_>),
        mut first: Put,
        others: Vec<Waiting>,
    ) -> io::Result<Option<Vec<u8>>> {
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
                let (key, value) = put.fields()?;
                let error = if put.native && present {
                    let (hash, _) = self.inner.write_route(key);
                    let old = previous
                        .get(key)
                        .copied()
                        .or_else(|| locked.1.read_at(hash, key, || now));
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
                let mut put = std::mem::replace(
                    &mut waiter.put,
                    Put {
                        owned: None,
                        frame: Vec::new(),
                        native: false,
                        catalog: false,
                        subexpiry: false,
                    },
                );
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
                let (key, _) = promoted.put.fields()?;
                let (hash, _) = self.inner.write_route(key);
                let result =
                    self.commit_overlapping(lane, (hash, locked.1), promoted.put, admitted);
                *promoted.reply.lock() = Some(result);
            } else {
                drop(locked.1);
            }
            self.healthy().and_then(|()| Err(error))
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
    ) -> io::Result<Option<Vec<u8>>> {
        let mut followers = Followers {
            lane,
            journal: &self.journal,
            entries: others,
            armed: true,
        };
        let put = |mut put: Put| {
            let previous = put.owned.is_some();
            let (key, value) = put.take_row()?;
            crate::native::search::order::update(
                self,
                &key,
                crate::native::WriteIntent::All,
                |entry| {
                    (
                        Change::set(value),
                        entry.filter(|_| previous).map(|row| row.value.to_vec()),
                    )
                },
            )
        };
        let result = (|| {
            let old = put(first)?;
            for waiter in &mut followers.entries {
                let queued = std::mem::replace(
                    &mut waiter.put,
                    Put {
                        owned: None,
                        frame: Vec::new(),
                    },
                );
                let previous = put(queued)?;
                *waiter.reply.lock() = Some(Ok(previous));
            }
            Ok::<_, io::Error>(old)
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
