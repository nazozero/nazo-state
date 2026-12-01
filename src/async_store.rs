//! Early memory publication with explicitly separate persistence confirmation.

use crate::async_commit::{AsyncCommitter, AsyncOptions, AsyncStatus};
use crate::durable::{Operation, absolute_deadline, codec_error, encode_operation, recover_store};
use crate::store::TxError;
use crate::{Change, EntryRef, PreparedRead, Store, SweepStats};
use serde::{Serialize, de::DeserializeOwned};
use std::borrow::Borrow;
use std::hash::Hash;
use std::io::{self, Write};
use std::path::Path;
use std::time::{Instant, SystemTime};

/// A published result and its independently waitable persistence receipt.
///
/// Success means the in-memory operation completed and its WAL record was
/// admitted. It does not promise that the writer is still healthy on return.
/// Failure after admission is reported by the receipt and store status; it does
/// not undo memory that another operation may already have observed.
pub struct Accepted<'a, R> {
    pub value: R,
    pub receipt: Receipt<'a>,
}

impl<'a, R> Accepted<'a, R> {
    pub fn map<T>(self, map: impl FnOnce(R) -> T) -> Accepted<'a, T> {
        Accepted {
            value: map(self.value),
            receipt: self.receipt,
        }
    }
}

/// Confirmation of a fixed FIFO prefix belonging to one open store instance.
///
/// A receipt borrows its owner: it cannot accidentally confirm a different
/// store, survive reopening, or extend to later requests. Waiting does not hold
/// store shards. A failed wait means persistence is uncertain, not that the
/// accepted mutation was rolled back. Previously confirmed prefixes remain
/// confirmed even if a later record fails.
#[derive(Clone, Copy)]
pub struct Receipt<'a> {
    owner: &'a AsyncCommitter,
    ticket: u64,
}

impl Receipt<'_> {
    /// Diagnostic sequence within this open handle; not a restart-stable LSN.
    pub fn ticket(&self) -> u64 {
        self.ticket
    }

    /// Wait until complete frames through this ticket have reached the OS.
    /// This is not a power-loss guarantee.
    pub fn wait_written(&self) -> io::Result<()> {
        self.owner.wait_written(self.ticket)
    }

    /// Request and wait for `sync_data` through this fixed ticket.
    /// The filesystem and storage device must honor their synchronization API.
    pub fn wait_durable(&self) -> io::Result<()> {
        self.owner.wait_durable(self.ticket)
    }
}

/// The native Store with bounded asynchronous WAL admission.
///
/// This explicitly opts into losing accepted, unconfirmed data on process or
/// machine failure. Transactions still publish atomically under the original
/// Store locks. Encoding and admission happen before publication. After opening,
/// WAL append and sync run in one background thread; open/recovery still do I/O
/// on their caller. The thread takes currently ready work,
/// writes each complete transaction frame in FIFO order, and synchronizes
/// according to [`crate::AsyncSyncPolicy`]. The default syncs each batch;
/// `OnBarrier` syncs only on explicit durable waits, barriers, finish or close.
/// There is no artificial batching sleep or promised maximum time to durability.
///
/// On admission/encoding error no staged memory change is published. A full
/// byte/record budget returns `WouldBlock`, without waiting for disk or retrying
/// a `FnOnce` callback. Application side effects inside callbacks remain outside
/// transaction rollback. After terminal background failure, new admissions and
/// ordinary reads fail; already accepted receipts still describe their outcome.
///
/// Ordinary reads may observe accepted but unconfirmed data. Use
/// [`Self::read_with_receipt`] to confirm the prefix underlying an observation.
/// Even waiting for durability after every mutation does not change this early
/// visibility contract into [`crate::DurableStore`]'s sync-before-publication
/// contract. Both wrappers use the same Store, codec and WAL recovery format.
///
/// The options bound retained encoded backlog and queue records, not native
/// table size, allocator metadata or application-owned values. Each concurrent
/// encoder is separately limited to `max_pending_bytes - 20` bytes. Only owners
/// of shard write locks encode. Borrowed native values never escape to the WAL
/// thread: an owned byte buffer is moved to it without another payload copy.
/// With `OnBarrier`, written buffers return their credits before sync: the
/// accepted-minus-durable gap and its age may grow without bound. The queue
/// limits do not promise a loss window or bound dirty kernel pages/WAL disk use.
///
/// Callbacks, Hash, Eq, destructors and serialization have the same no-reentry,
/// no-hidden-mutation obligations as DurableStore. Hash, Eq and destructors must
/// not panic. Trusted schemas/directories and a trustworthy wall clock are
/// required for recovery. Drop drains and joins the worker but cannot report
/// errors: call [`Self::finish`] or [`Self::close`] when confirmation is needed.
pub struct AsyncStore<K, V> {
    inner: Store<K, V>,
    journal: AsyncCommitter,
    max_payload_bytes: usize,
}

/// A stable repeated query which retains the asynchronous health check.
pub struct AsyncPreparedRead<'a, K, V, Q: ?Sized> {
    prepared: PreparedRead<'a, K, V, Q>,
    journal: &'a AsyncCommitter,
}

impl<K, V, Q: Eq + ?Sized> AsyncPreparedRead<'_, K, V, Q>
where
    K: Borrow<Q>,
{
    #[inline]
    pub fn read<R>(&self, read: impl FnOnce(Option<&V>) -> R) -> io::Result<R> {
        self.prepared.read(|value| {
            healthy(self.journal)?;
            Ok(read(value))
        })
    }
}

impl<K, V> AsyncStore<K, V>
where
    K: Eq + Hash + Serialize + DeserializeOwned,
    V: Serialize + DeserializeOwned,
{
    pub fn open(path: impl AsRef<Path>, options: AsyncOptions) -> io::Result<Self> {
        Self::open_with_shards(path, 256, options)
    }

    pub fn open_with_shards(
        path: impl AsRef<Path>,
        shards: usize,
        options: AsyncOptions,
    ) -> io::Result<Self> {
        let max_payload_bytes = options.max_pending_bytes.checked_sub(20).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "WAL byte budget is too small")
        })?;
        if max_payload_bytes == 0 || options.max_pending_records == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "WAL limits must admit at least one nonempty transaction frame",
            ));
        }
        let (inner, journal) = recover_store(path.as_ref(), shards)?;
        Ok(Self {
            inner,
            journal: AsyncCommitter::new(journal, options)?,
            max_payload_bytes,
        })
    }

    #[inline]
    pub fn read<Q, R>(&self, key: &Q, read: impl FnOnce(Option<&V>) -> R) -> io::Result<R>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.inner.read(key, |value| {
            healthy(&self.journal)?;
            Ok(read(value))
        })
    }

    /// Return an observation and a fence covering every accepted predecessor it
    /// could have observed. This may also include unrelated concurrent records.
    pub fn read_with_receipt<Q, R>(
        &self,
        key: &Q,
        read: impl FnOnce(Option<&V>) -> R,
    ) -> io::Result<Accepted<'_, R>>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.inner.read(key, |value| {
            healthy(&self.journal)?;
            let value = read(value);
            self.accepted(value, None)
        })
    }

    #[inline]
    pub fn prepare_read<'a, Q>(&'a self, key: &'a Q) -> AsyncPreparedRead<'a, K, V, Q>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        AsyncPreparedRead {
            prepared: self.inner.prepare_read(key),
            journal: &self.journal,
        }
    }

    pub fn insert(&self, key: K, value: V) -> io::Result<Accepted<'_, Option<V>>> {
        self.change(key, |_| (Change::set(value), ()))
            .map(|accepted| accepted.map(|(_, old)| old))
    }

    pub fn insert_until(
        &self,
        key: K,
        value: V,
        deadline: Instant,
    ) -> io::Result<Accepted<'_, Option<V>>> {
        self.change(key, |_| (Change::until(value, deadline), ()))
            .map(|accepted| accepted.map(|(_, old)| old))
    }

    pub fn update<R>(
        &self,
        key: K,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
    ) -> io::Result<Accepted<'_, R>> {
        self.change(key, update)
            .map(|accepted| accepted.map(|(value, _)| value))
    }

    pub fn insert_if_absent(
        &self,
        key: K,
        value: V,
        expires_at: Option<Instant>,
    ) -> io::Result<Accepted<'_, bool>> {
        self.update(key, |entry| {
            if entry.is_some() {
                (Change::Keep, Some(value))
            } else {
                (Change::Put { value, expires_at }, None)
            }
        })
        .map(|accepted| accepted.map(|unused| unused.is_none()))
    }

    pub fn remove(&self, key: K) -> io::Result<Accepted<'_, Option<V>>> {
        self.change(key, |_| (Change::Delete, ()))
            .map(|accepted| accepted.map(|(_, old)| old))
    }

    pub fn set_expiration<Q>(
        &self,
        key: &Q,
        expires_at: Option<Instant>,
    ) -> io::Result<Accepted<'_, bool>>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        healthy(&self.journal)?;
        let mut ticket = None;
        let changed = self
            .inner
            .change_expiration(key, expires_at, |key, value, expires_at| {
                let wall = SystemTime::now();
                let monotonic = Instant::now();
                let operation = if expires_at.is_some_and(|deadline| deadline <= monotonic) {
                    Operation::Delete { key }
                } else {
                    Operation::Put {
                        key,
                        value,
                        expires_at: absolute_deadline(expires_at, wall, monotonic)?,
                    }
                };
                ticket = Some(self.append(&[operation])?);
                Ok::<_, io::Error>(())
            })?;
        self.accepted(changed, ticket)
    }

    /// Publish all declared changes atomically and admit one complete WAL frame.
    /// An all-Keep callback gets a fence without generating a redundant frame.
    pub fn transaction<const N: usize, R>(
        &self,
        keys: [K; N],
        update: impl FnOnce([Option<EntryRef<'_, V>>; N]) -> ([Change<V>; N], R),
    ) -> io::Result<Accepted<'_, R>> {
        healthy(&self.journal)?;
        let mut ticket = None;
        let result = self
            .inner
            .transact(keys, update, |keys, changes| {
                let wall = SystemTime::now();
                let monotonic = Instant::now();
                let mut operations = Vec::with_capacity(N);
                for (key, change) in keys.iter().zip(changes) {
                    if let Some(operation) = encode_operation(key, change, wall, monotonic)? {
                        operations.push(operation);
                    }
                }
                ticket = Some(self.append(&operations)?);
                Ok::<_, io::Error>(())
            })
            .map_err(|error| match error {
                TxError::Duplicate => {
                    io::Error::new(io::ErrorKind::InvalidInput, crate::DuplicateKey)
                }
                TxError::Commit(error) => error,
            })?;
        self.accepted(result, ticket)
    }

    /// Capture the current accepted prefix and request its synchronization.
    /// Returns without waiting for disk; use the receipt to await completion.
    /// This is a persistence fence, not a cross-key memory snapshot.
    pub fn barrier(&self) -> io::Result<Receipt<'_>> {
        Ok(Receipt {
            owner: &self.journal,
            ticket: self.journal.barrier()?,
        })
    }

    /// Confirm the prefix accepted when this method is entered.
    pub fn finish(&self) -> io::Result<()> {
        self.journal.finish()
    }

    /// Confirm all preceding admissions, then release the worker/directory lock.
    pub fn close(self) -> io::Result<()> {
        self.finish()
    }

    pub fn status(&self) -> AsyncStatus {
        self.journal.status()
    }

    pub fn sweep(&self, shard_budget: usize) -> io::Result<SweepStats> {
        healthy(&self.journal)?;
        Ok(self.inner.sweep(shard_budget))
    }

    pub fn shrink_to_fit(&self) -> io::Result<()> {
        healthy(&self.journal)?;
        self.inner.shrink_to_fit();
        Ok(())
    }

    pub fn resident_len(&self) -> io::Result<usize> {
        healthy(&self.journal)?;
        Ok(self.inner.resident_len())
    }

    fn change<R>(
        &self,
        key: K,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
    ) -> io::Result<Accepted<'_, (R, Option<V>)>> {
        healthy(&self.journal)?;
        let mut ticket = None;
        let result = self.inner.mutate(key, update, |key, change| {
            let operation = encode_operation(key, change, SystemTime::now(), Instant::now())?
                .expect("Store does not invoke before_publish for Keep");
            ticket = Some(self.append(&[operation])?);
            Ok::<_, io::Error>(())
        })?;
        self.accepted(result, ticket)
    }

    fn append(&self, operations: &[Operation<&K, &V>]) -> io::Result<u64> {
        let bytes = bounded_encode(operations, self.max_payload_bytes)?;
        self.journal.try_append(bytes)
    }

    fn accepted<R>(&self, value: R, ticket: Option<u64>) -> io::Result<Accepted<'_, R>> {
        // Once admitted/published, never replace an acceptance with a late I/O
        // error. No-op observations have no record and capture a covering fence.
        let ticket = match ticket {
            Some(ticket) => ticket,
            None => self.journal.fence()?,
        };
        Ok(Accepted {
            value,
            receipt: Receipt {
                owner: &self.journal,
                ticket,
            },
        })
    }
}

fn healthy(journal: &AsyncCommitter) -> io::Result<()> {
    if journal.is_failed() {
        Err(io::Error::other(
            "asynchronous persistence failed; inspect receipts and reopen the store",
        ))
    } else {
        Ok(())
    }
}

/// A single-pass owned encoder with an explicit per-caller allocation bound.
fn bounded_encode<T: Serialize + ?Sized>(value: &T, limit: usize) -> io::Result<Vec<u8>> {
    struct Buffer {
        bytes: Vec<u8>,
        limit: usize,
        error: Option<io::ErrorKind>,
    }
    impl Write for Buffer {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            let length = self.bytes.len().checked_add(data.len());
            let Some(length) = length.filter(|n| *n <= self.limit) else {
                self.error = Some(io::ErrorKind::InvalidInput);
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "encoded WAL frame exceeds byte budget",
                ));
            };
            if length > self.bytes.capacity() {
                let capacity = length
                    .max(self.bytes.capacity().saturating_mul(2))
                    .max(64)
                    .min(self.limit);
                if self
                    .bytes
                    .try_reserve_exact(capacity - self.bytes.len())
                    .is_err()
                {
                    self.error = Some(io::ErrorKind::OutOfMemory);
                    return Err(io::Error::new(
                        io::ErrorKind::OutOfMemory,
                        "cannot allocate WAL encoding buffer",
                    ));
                }
            }
            self.bytes.extend_from_slice(data);
            Ok(data.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let mut output = Buffer {
        bytes: Vec::new(),
        limit,
        error: None,
    };
    if let Err(error) = postcard::to_io(value, &mut output) {
        return Err(match output.error {
            Some(kind) => io::Error::new(kind, "bounded WAL encoding failed before publication"),
            None => codec_error(error),
        });
    }
    Ok(output.bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DurableStore;
    use serde::{Deserialize, Serializer};
    use std::fs;
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;
    use std::time::Duration;

    static NEXT: AtomicU64 = AtomicU64::new(0);
    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            let root = std::env::var_os("NAZO_TEST_DIRECTORY")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            Self(root.join(format!(
                "nazo-async-store-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            )))
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn paused(
        directory: &Directory,
        options: AsyncOptions,
        fail_writes: bool,
    ) -> (AsyncStore<u64, u64>, Arc<crate::async_commit::TestGate>) {
        let (inner, mut journal) = recover_store(&directory.0, 16).unwrap();
        if fail_writes {
            journal.fail_writes();
        }
        let (journal, gate) = AsyncCommitter::test_paused(journal, options);
        gate.reached();
        (
            AsyncStore {
                inner,
                journal,
                max_payload_bytes: options.max_pending_bytes - 20,
            },
            gate,
        )
    }

    #[test]
    fn memory_publication_and_noop_fences_progress_while_wal_is_blocked() {
        let dir = Directory::new();
        let (store, gate) = paused(
            &dir,
            AsyncOptions {
                max_pending_bytes: 1024,
                max_pending_records: 2,
                ..AsyncOptions::default()
            },
            false,
        );
        let first = store.insert(1, 10).unwrap();
        let second = store
            .transaction([1, 2], |e| {
                assert_eq!(*e[0].unwrap().value, 10);
                ([Change::set(20), Change::set(30)], 7)
            })
            .unwrap();
        assert_eq!(second.value, 7);
        assert_eq!(store.read(&1, |v| v.copied()).unwrap(), Some(20));
        assert_eq!(store.read(&2, |v| v.copied()).unwrap(), Some(30));
        assert_eq!(store.status().written, 0);
        assert_eq!(store.status().durable, 0);
        assert_eq!(store.status().pending_records, 2);
        let observed = store.read_with_receipt(&1, |v| v.copied()).unwrap();
        assert_eq!(observed.receipt.ticket(), second.receipt.ticket());
        let keep = store
            .transaction([1, 2], |_| ([Change::Keep, Change::Keep], 19))
            .unwrap();
        assert_eq!(keep.receipt.ticket(), second.receipt.ticket());
        assert!(!store.insert_if_absent(1, 99, None).unwrap().value);
        assert_eq!(store.status().accepted, 2);
        // Full admission rejects the whole transaction, including its first key.
        let error = store
            .transaction([1, 2], |_| ([Change::set(90), Change::set(99)], ()))
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::WouldBlock);
        assert_eq!(
            store.insert(3, 99).err().unwrap().kind(),
            io::ErrorKind::WouldBlock
        );
        assert_eq!(store.read(&1, |v| v.copied()).unwrap(), Some(20));
        assert_eq!(store.read(&2, |v| v.copied()).unwrap(), Some(30));
        assert_eq!(store.read(&3, |v| v.copied()).unwrap(), None);
        gate.release();
        first.receipt.wait_written().unwrap();
        keep.receipt.wait_durable().unwrap();
        store.close().unwrap();
        let recovered = DurableStore::<u64, u64>::open(&dir.0).unwrap();
        assert_eq!(recovered.read(&1, |v| v.copied()).unwrap(), Some(20));
        assert_eq!(recovered.read(&2, |v| v.copied()).unwrap(), Some(30));
        assert_eq!(recovered.read(&3, |v| v.copied()).unwrap(), None);
    }

    #[test]
    fn an_accepted_memory_result_is_not_relabelled_as_unpublished_after_io_failure() {
        let dir = Directory::new();
        let (store, gate) = paused(&dir, AsyncOptions::default(), true);
        let accepted = store.insert(1, 42).unwrap();
        assert_eq!(store.read(&1, |v| v.copied()).unwrap(), Some(42));
        let prepared = store.prepare_read(&1);
        gate.release();
        assert!(accepted.receipt.wait_written().is_err());
        assert!(accepted.receipt.wait_durable().is_err());
        assert_eq!(accepted.receipt.ticket(), 1);
        assert_eq!(store.status().accepted, 1);
        assert!(store.status().failed);
        // Inspect the native core only in this test to prove there was no rollback.
        assert_eq!(store.inner.read(&1, |v| v.copied()), Some(42));
        assert!(store.read(&1, |v| v.copied()).is_err());
        assert!(prepared.read(|v| v.copied()).is_err());
        assert!(store.insert(2, 43).is_err());
        assert!(store.finish().is_err());
        // Failed but still-live handles keep exclusive directory ownership.
        assert!(DurableStore::<u64, u64>::open(&dir.0).is_err());
        drop(store);
        let recovered = DurableStore::<u64, u64>::open(&dir.0).unwrap();
        assert_eq!(recovered.read(&1, |v| v.copied()).unwrap(), None);
    }

    #[derive(Deserialize)]
    struct Fallible(u64);
    impl Serialize for Fallible {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            if self.0 == 99 {
                return Err(serde::ser::Error::custom("injected serialization error"));
            }
            serializer.serialize_u64(self.0)
        }
    }

    #[test]
    fn serialization_failure_and_oversized_payload_never_publish_partial_state() {
        let dir = Directory::new();
        let store = AsyncStore::<u64, Fallible>::open(&dir.0, AsyncOptions::default()).unwrap();
        store.insert(1, Fallible(1)).unwrap();
        store.insert(2, Fallible(2)).unwrap();
        assert!(
            store
                .transaction([1, 2], |_| (
                    [Change::set(Fallible(3)), Change::set(Fallible(99))],
                    ()
                ))
                .is_err()
        );
        assert_eq!(store.read(&1, |v| v.unwrap().0).unwrap(), 1);
        assert_eq!(store.read(&2, |v| v.unwrap().0).unwrap(), 2);
        assert_eq!(store.status().accepted, 2);
        store.close().unwrap();
        let recovered = DurableStore::<u64, Fallible>::open(&dir.0).unwrap();
        assert_eq!(recovered.read(&1, |v| v.unwrap().0).unwrap(), 1);
        assert_eq!(recovered.read(&2, |v| v.unwrap().0).unwrap(), 2);

        let bytes_dir = Directory::new();
        let bytes = AsyncStore::<u64, Vec<u8>>::open(
            &bytes_dir.0,
            AsyncOptions {
                max_pending_bytes: 256,
                max_pending_records: 2,
                ..AsyncOptions::default()
            },
        )
        .unwrap();
        assert_eq!(
            bytes.insert(1, vec![7; 4096]).err().unwrap().kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(bytes.status().accepted, 0);
        assert!(bytes.read(&1, |v| v.is_none()).unwrap());
        bytes
            .insert(1, vec![8; 32])
            .unwrap()
            .receipt
            .wait_durable()
            .unwrap();
    }

    #[test]
    fn callback_panic_and_duplicate_keys_do_not_admit_records() {
        let dir = Directory::new();
        let store = AsyncStore::<u64, u64>::open(&dir.0, AsyncOptions::default()).unwrap();
        assert!(
            catch_unwind(AssertUnwindSafe(|| {
                let _ = store.transaction([1, 2], |_| -> ([Change<u64>; 2], ()) {
                    panic!("abort callback")
                });
            }))
            .is_err()
        );
        assert_eq!(
            store
                .transaction([1, 1], |_| ([Change::set(1), Change::set(2)], ()))
                .err()
                .unwrap()
                .kind(),
            io::ErrorKind::InvalidInput
        );
        assert_eq!(store.status().accepted, 0);
        assert_eq!(store.resident_len().unwrap(), 0);
        store.insert(1, 3).unwrap().receipt.wait_durable().unwrap();
    }

    #[test]
    fn dependent_concurrent_transactions_recover_in_their_publication_order() {
        for sync_policy in [
            crate::AsyncSyncPolicy::EachBatch,
            crate::AsyncSyncPolicy::OnBarrier,
        ] {
            let dir = Directory::new();
            let store = AsyncStore::<u64, u64>::open(
                &dir.0,
                AsyncOptions {
                    sync_policy,
                    ..AsyncOptions::default()
                },
            )
            .unwrap();
            thread::scope(|scope| {
                for worker in 1..=4u64 {
                    let store = &store;
                    scope.spawn(move || {
                        for _ in 0..200 {
                            let accepted = store
                                .transaction([0, worker], |e| {
                                    let next = e[0].map_or(1, |entry| *entry.value + 1);
                                    ([Change::set(next), Change::set(next)], next)
                                })
                                .unwrap();
                            assert_eq!(accepted.receipt.ticket(), accepted.value);
                        }
                    });
                }
            });
            store.finish().unwrap();
            assert_eq!(store.status().durable, 800);
            assert_eq!(store.status().pending_records, 0);
            let latest = (1..=4)
                .map(|key| store.read(&key, |v| v.copied()).unwrap().unwrap())
                .collect::<Vec<_>>();
            store.close().unwrap();
            let recovered = DurableStore::<u64, u64>::open(&dir.0).unwrap();
            assert_eq!(recovered.read(&0, |v| v.copied()).unwrap(), Some(800));
            for (key, value) in (1..=4).zip(latest) {
                assert_eq!(recovered.read(&key, |v| v.copied()).unwrap(), Some(value));
            }
        }
    }

    #[test]
    fn explicit_barrier_drives_sync_but_read_and_keep_receipts_do_not() {
        let dir = Directory::new();
        let store = AsyncStore::<u64, u64>::open(
            &dir.0,
            AsyncOptions {
                sync_policy: crate::AsyncSyncPolicy::OnBarrier,
                ..AsyncOptions::default()
            },
        )
        .unwrap();
        let first = store.insert(1, 11).unwrap();
        first.receipt.wait_written().unwrap();
        let second = store
            .transaction([1, 2], |_| ([Change::set(12), Change::set(22)], ()))
            .unwrap();
        second.receipt.wait_written().unwrap();
        let read = store.read_with_receipt(&1, |value| value.copied()).unwrap();
        let keep = store
            .transaction([1, 2], |_| ([Change::Keep, Change::Keep], ()))
            .unwrap();
        assert_eq!(read.value, Some(12));
        assert_eq!(read.receipt.ticket(), second.receipt.ticket());
        assert_eq!(keep.receipt.ticket(), second.receipt.ticket());
        assert_eq!(store.status().durable, 0);
        let barrier = store.barrier().unwrap();
        assert_eq!(barrier.ticket(), second.receipt.ticket());
        // The public barrier requests sync even if its receipt is not waited on.
        let deadline = Instant::now() + Duration::from_secs(10);
        while store.status().durable < barrier.ticket() {
            assert!(
                Instant::now() < deadline,
                "explicit barrier did not request sync"
            );
            thread::sleep(Duration::from_millis(1));
        }
        read.receipt.wait_durable().unwrap();
        keep.receipt.wait_durable().unwrap();
        store.insert(3, 33).unwrap().receipt.wait_written().unwrap();
        assert_eq!(store.status().durable, second.receipt.ticket());
        store.close().unwrap();
        let recovered = DurableStore::<u64, u64>::open(&dir.0).unwrap();
        assert_eq!(
            recovered.read(&1, |value| value.copied()).unwrap(),
            Some(12)
        );
        assert_eq!(
            recovered.read(&2, |value| value.copied()).unwrap(),
            Some(22)
        );
        assert_eq!(
            recovered.read(&3, |value| value.copied()).unwrap(),
            Some(33)
        );
    }

    #[test]
    fn ttl_native_ownership_and_existing_wal_format_are_preserved() {
        let dir = Directory::new();
        {
            let sync = DurableStore::<u64, Vec<u64>>::open(&dir.0).unwrap();
            sync.insert(1, vec![10, 20]).unwrap();
            sync.checkpoint().unwrap();
        }
        {
            let store = AsyncStore::<u64, Vec<u64>>::open(&dir.0, AsyncOptions::default()).unwrap();
            assert_eq!(store.remove(1).unwrap().value, Some(vec![10, 20]));
            store.insert(2, vec![30, 40]).unwrap();
            assert!(
                store
                    .set_expiration(&2, Some(Instant::now() + Duration::from_secs(60)))
                    .unwrap()
                    .value
            );
            assert!(store.set_expiration(&2, None).unwrap().value);
            store
                .insert_until(3, vec![50], Instant::now() - Duration::from_secs(1))
                .unwrap();
            assert!(!store.set_expiration(&3, None).unwrap().value);
            store.finish().unwrap();
        }
        let recovered = DurableStore::<u64, Vec<u64>>::open(&dir.0).unwrap();
        assert_eq!(recovered.read(&1, |v| v.cloned()).unwrap(), None);
        assert_eq!(
            recovered.read(&2, |v| v.cloned()).unwrap(),
            Some(vec![30, 40])
        );
        assert_eq!(recovered.read(&3, |v| v.cloned()).unwrap(), None);
    }
}
