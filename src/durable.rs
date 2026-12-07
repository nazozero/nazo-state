#[cfg(target_os = "linux")]
mod overlap;
#[cfg(not(target_os = "linux"))]
use crate::commit::Committer;
#[cfg(any(test, not(target_os = "linux")))]
use crate::journal::Journal;
#[cfg(target_os = "linux")]
use crate::route::Committer;
use crate::store::TxError;
use crate::{Change, EntryRef, PreparedRead, Store, SweepStats, TooManyWriteKeys};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::borrow::Borrow;
use std::hash::Hash;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

#[derive(Serialize, Deserialize)]
enum Operation<K, V> {
    Put {
        key: K,
        value: V,
        expires_at: Option<SystemTime>,
    },
    Delete {
        key: K,
    },
}

fn apply_recovered<K: Eq + Hash, V>(
    inner: &Store<K, V>,
    wall: SystemTime,
    monotonic: Instant,
    operation: Operation<K, V>,
) -> io::Result<()> {
    match operation {
        Operation::Put {
            key,
            value,
            expires_at,
        } => match expires_at {
            None => {
                inner.insert(key, value);
            }
            Some(deadline) => match deadline.duration_since(wall) {
                Ok(remaining) if !remaining.is_zero() => {
                    let deadline = monotonic.checked_add(remaining).ok_or_else(|| {
                        invalid("recovered deadline exceeds the monotonic clock range")
                    })?;
                    inner.insert_until(key, value, deadline);
                }
                _ => {
                    inner.remove(&key);
                }
            },
        },
        Operation::Delete { key } => {
            inner.remove(&key);
        }
    }
    Ok(())
}

#[cfg(feature = "fixed-clock")]
mod byte_recovery;

/// A native store that synchronizes complete transactions before publication.
pub type DurableStore<K, V> = PersistentStore<K, V, true>;

/// A native store that writes complete WAL transactions to the OS before publication.
/// Successful writes survive process termination while the OS and files remain intact.
/// System failure may lose an unsynchronized suffix or leave corruption that recovery
/// rejects. Call [`Self::sync`] for stable-storage confirmation. Drop adds no barrier.
/// I/O failure closes reads and writes. Previously published changes remain applied.
/// Use one instance for all state whose dependencies must be recovered together.
pub type WriteStore<K, V> = PersistentStore<K, V, false>;
pub type DurablePreparedRead<'a, K, V, Q> = PersistentPreparedRead<'a, K, V, Q, true>;
pub type WritePreparedRead<'a, K, V, Q> = PersistentPreparedRead<'a, K, V, Q, false>;

/// A fixed written transaction prefix tied to one open WriteStore.
/// The sequence is diagnostic, local to this open handle, and cannot be reused
/// after reopening. Later frames may also reach storage when this prefix is synced.
#[derive(Clone, Copy)]
pub struct WrittenPrefix<'a> {
    owner: &'a Committer<false>,
    sequence: u64,
}
impl WrittenPrefix<'_> {
    pub fn sequence(&self) -> u64 {
        self.sequence
    }
    /// Synchronize at least this prefix. On error, its unconfirmed durability is
    /// uncertain. This does not undo any already published memory or prior ACK.
    pub fn sync(&self) -> io::Result<()> {
        self.owner.sync_prefix()
    }
}

impl<K, V> PersistentStore<K, V, false> {
    /// Capture the completed OS-write prefix, including all earlier successful
    /// calls. Concurrent incomplete writes may be excluded. Capturing performs no I/O.
    pub fn written_prefix(&self) -> io::Result<WrittenPrefix<'_>> {
        Ok(WrittenPrefix {
            owner: &self.journal,
            sequence: self.journal.written_prefix()?,
        })
    }
    /// Capture and synchronize a fixed prefix without holding any shard lock.
    pub fn sync(&self) -> io::Result<()> {
        self.written_prefix()?.sync()
    }
}

/// Shared implementation of the instance-level Write and Sync contracts.
///
/// Before publication, [`WriteStore`] completes transaction-frame writes to the OS;
/// [`DurableStore`] additionally synchronizes them. A successful Write mutation
/// alone does not confirm stable storage; use its explicit prefix barrier or a
/// checkpoint when that guarantee is required. Memory-only [`Store`] mutations
/// provide no persistence guarantee.
///
/// Native values use Serde/Postcard only on the persistence path. Memory-only
/// stores do not require Serde. One journal serializes persistent commits while
/// unrelated memory reads remain independent. An I/O failure requires reopening.
///
/// Persisted deadlines are absolute UTC timestamps. A trustworthy wall clock is
/// required across restarts. The same key/value schema must be used on reopen.
///
/// Callbacks must not re-enter this store. Hashing, equality and destructors must
/// not panic or re-enter. Interior mutability and external aliases are outside
/// transaction isolation and rollback: only mutations through this API enter
/// the journal. Serialization must not mutate stored values. Write callback
/// admission checks journal health under the acquired shard locks. An admitted
/// callback can overlap a later I/O failure on another shard.
pub struct PersistentStore<K, V, const SYNC: bool> {
    inner: Store<K, V>,
    #[cfg(target_os = "linux")]
    put_lanes: Box<[overlap::Lane<K, V>]>,
    journal: Committer<SYNC>,
    #[cfg(feature = "fixed-clock")]
    clock: Option<crate::FixedClock>,
}

/// A prehashed durable-store read which still checks journal health on every call.
///
/// The query's `Hash`/`Eq` identity must remain stable, as with [`PreparedRead`].
/// Read callbacks execute under a shard read lock and must not re-enter the store.
pub struct PersistentPreparedRead<'a, K, V, Q: ?Sized, const SYNC: bool> {
    prepared: PreparedRead<'a, K, V, Q>,
    journal: &'a Committer<SYNC>,
}
impl<K, V, Q: Eq + ?Sized, const SYNC: bool> PersistentPreparedRead<'_, K, V, Q, SYNC>
where
    K: Borrow<Q>,
{
    #[inline]
    pub fn read<R>(&self, read: impl FnOnce(Option<&V>) -> R) -> io::Result<R> {
        self.prepared.read(|value| {
            if self.journal.is_failed() {
                Err(io::Error::other(
                    "persistence I/O failed; close and reopen the store",
                ))
            } else {
                Ok(read(value))
            }
        })
    }
}

#[cfg(target_os = "linux")]
impl<K, V> PersistentStore<K, V, true>
where
    K: Eq + Hash + Serialize + DeserializeOwned,
    V: Serialize + DeserializeOwned,
{
    /// Create a Linux parallel extent directory for a new Sync store. Existing
    /// directories retain their recorded format. Ordinary openers can reopen it.
    pub fn open_parallel_with_shards(path: impl AsRef<Path>, shards: usize) -> io::Result<Self> {
        Self::open_at(
            path,
            shards,
            SystemTime::now(),
            Instant::now(),
            true,
            #[cfg(feature = "fixed-clock")]
            None,
        )
    }
}

impl<K, V, const SYNC: bool> PersistentStore<K, V, SYNC>
where
    K: Eq + Hash + Serialize + DeserializeOwned,
    V: Serialize + DeserializeOwned,
{
    /// Independently admitted, unconditional puts of one key, in admission
    /// order. Keep their individual WAL frames: a failed write can expose a
    /// legal whole-frame prefix on reopen. Readers see only the confirmed end
    /// of this group. A connection must not submit an unadmitted suffix here.
    #[doc(hidden)]
    #[cfg(all(target_os = "linux", feature = "fixed-clock"))]
    pub fn sync_independent_puts(&self, key: K, mut values: Vec<V>) -> io::Result<()>
    where
        V: Into<Vec<u8>>,
    {
        self.healthy()?;
        if values.len() > crate::MAX_WRITE_KEYS {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "too many independent puts",
            ));
        }
        let Some(last) = values.pop() else {
            return Ok(());
        };
        if !self.supports_independent_puts() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "not a single WAL",
            ));
        }
        // Serialize each original transaction in order. Once its bytes are
        // encoded, the discarded native value can supply the next frame's
        // allocation. Only the final native value is installed in the store.
        let encode = |value: &V, buffer: Vec<u8>| {
            let ops = [Operation::Put {
                key: &key,
                value,
                expires_at: None,
            }];
            postcard::to_io(ops.as_slice(), buffer).map_err(codec_error)
        };
        let mut frames = Vec::with_capacity(values.len() + 1);
        let mut buffer = Vec::new();
        for value in values {
            frames.push(encode(&value, buffer)?);
            buffer = value.into();
            buffer.clear();
        }
        frames.push(encode(&last, buffer)?);
        self.inner.mutate(
            key,
            || self.healthy(),
            |_| (Change::set(last), ()),
            |_, _| self.journal.append_frames(frames),
        )?;
        self.healthy()
    }

    #[doc(hidden)]
    #[cfg(all(target_os = "linux", feature = "fixed-clock"))]
    pub fn supports_independent_puts(&self) -> bool {
        SYNC && self.journal.supports_independent_frames()
    }

    /// Synchronize all completed writes captured at this call. Sync instances
    /// already establish this guarantee on every successful mutation.
    pub fn durability_barrier(&self) -> io::Result<()> {
        if SYNC {
            self.healthy()
        } else {
            self.journal.written_prefix()?;
            self.journal.sync_prefix()
        }
    }

    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::open_with_shards(path, crate::default_shard_count())
    }

    pub fn open_with_shards(path: impl AsRef<Path>, shards: usize) -> io::Result<Self> {
        let wall = SystemTime::now();
        let monotonic = Instant::now();
        Self::open_at(
            path,
            shards,
            wall,
            monotonic,
            SYNC && cfg!(target_os = "linux"),
            #[cfg(feature = "fixed-clock")]
            None,
        )
    }

    /// Open using the caller's exact, lifetime-fixed deadline correspondence.
    /// The journal format is unchanged. Use this same clock for input deadlines;
    /// it deliberately does not follow later wall-clock steps within this process.
    #[cfg(feature = "fixed-clock")]
    pub fn open_with_shards_and_clock(
        path: impl AsRef<Path>,
        shards: usize,
        clock: crate::FixedClock,
    ) -> io::Result<Self> {
        let (wall, monotonic) = clock.sample().ok_or_else(|| invalid("clock range"))?;
        Self::open_at(path, shards, wall, monotonic, false, Some(clock))
    }

    fn open_at(
        path: impl AsRef<Path>,
        shards: usize,
        wall: SystemTime,
        monotonic: Instant,
        _parallel_if_new: bool,
        #[cfg(feature = "fixed-clock")] clock: Option<crate::FixedClock>,
    ) -> io::Result<Self> {
        let inner = Store::with_shards(0, shards);
        let replay = |bytes: &[u8]| {
            let (operations, remaining): (Vec<Operation<K, V>>, _) =
                postcard::take_from_bytes(bytes).map_err(codec_error)?;
            if !remaining.is_empty() {
                return Err(invalid("journal payload contains trailing bytes"));
            }
            for operation in operations {
                apply_recovered(&inner, wall, monotonic, operation)?;
            }
            Ok(())
        };
        #[cfg(target_os = "linux")]
        let journal = {
            let mut buf = Vec::new();
            Committer::open_frames(path.as_ref(), _parallel_if_new, |r, n, crc| {
                buf.resize(n, 0);
                r.read_exact(&mut buf)?;
                if crc32fast::hash(&buf) != crc {
                    return Err(invalid("journal frame checksum mismatch"));
                }
                replay(&buf)
            })?
        };
        #[cfg(not(target_os = "linux"))]
        let journal = Committer::new(Journal::open(path.as_ref(), replay)?);
        Ok(Self {
            #[cfg(target_os = "linux")]
            put_lanes: (0..if SYNC && matches!(&journal, Committer::Parallel(_)) {
                inner.shard_count()
            } else {
                0
            })
                .map(|_| overlap::Lane::new())
                .collect(),
            inner,
            journal,
            #[cfg(feature = "fixed-clock")]
            clock,
        })
    }

    #[inline]
    fn times(&self) -> io::Result<(SystemTime, Instant)> {
        #[cfg(feature = "fixed-clock")]
        if let Some(clock) = self.clock {
            return clock.sample().ok_or_else(|| invalid("clock range"));
        }
        Ok((SystemTime::now(), Instant::now()))
    }

    /// Borrow a value without decoding or copying it.
    #[inline]
    pub fn read<Q, R>(&self, key: &Q, read: impl FnOnce(Option<&V>) -> R) -> io::Result<R>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.inner.read(key, |value| {
            self.healthy()?;
            Ok(read(value))
        })
    }

    /// Read the remaining lifetime at one instant under shared shard protection.
    /// Returns the same missing, permanent and expiring states as [`Store::ttl`].
    /// A failed journal rejects the observation, including for missing keys.
    pub fn ttl<Q>(&self, key: &Q) -> io::Result<Option<Option<Duration>>>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.healthy()?;
        let remaining = self.inner.ttl(key);
        self.healthy()?;
        Ok(remaining)
    }

    /// Borrow an ordered dynamic snapshot. See [`Store::read_many_dyn`].
    /// Checks durable health before the user callback and again after unlocking.
    /// Reading appends no record and does not wait for an unrelated healthy commit.
    pub fn read_many_dyn<Q, R>(
        &self,
        keys: &[&Q],
        read: impl FnOnce(&[Option<&V>]) -> R,
    ) -> io::Result<R>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        let result = self
            .inner
            .read_many_dyn(keys, |values| {
                self.healthy()?;
                Ok::<R, io::Error>(read(values))
            })
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))??;
        self.healthy()?;
        Ok(result)
    }

    /// Prepare a stable repeated query while preserving the durable failure check.
    #[inline]
    pub fn prepare_read<'a, Q>(&'a self, key: &'a Q) -> PersistentPreparedRead<'a, K, V, Q, SYNC>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        PersistentPreparedRead {
            prepared: self.inner.prepare_read(key),
            journal: &self.journal,
        }
    }

    pub fn insert(&self, key: K, value: V) -> io::Result<Option<V>> {
        #[cfg(target_os = "linux")]
        if SYNC && let Committer::Parallel(p) = &self.journal {
            return self.blind_put(p, key, value, |k, v| {
                self.journal
                    .encode(
                        &[Operation::Put {
                            key: k,
                            value: v,
                            expires_at: None,
                        }][..],
                    )
                    .map_err(codec_error)
            });
        }
        self.change(key, |_| (Change::set(value), ()))
            .map(|(_, old)| old)
    }

    pub fn insert_until(&self, key: K, value: V, deadline: Instant) -> io::Result<Option<V>> {
        self.change(key, |_| (Change::until(value, deadline), ()))
            .map(|(_, old)| old)
    }

    /// Change a live entry's deadline without replacing its native value.
    ///
    /// `None` cancels expiration; absent or expired entries return false. A complete
    /// Put records the value for recovery; an elapsed new deadline uses Delete.
    /// Publication follows the instance's Write or Sync contract and never relies
    /// on an older incarnation.
    pub fn set_expiration<Q>(&self, key: &Q, expires_at: Option<Instant>) -> io::Result<bool>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.set_expiration_if(key, expires_at, |_| true)
    }

    /// Check the live entry's current deadline and change it under the same
    /// shard guard. A failed predicate leaves the WAL and entry untouched.
    pub fn set_expiration_if<Q>(
        &self,
        key: &Q,
        expires_at: Option<Instant>,
        accept: impl FnOnce(Option<Instant>) -> bool,
    ) -> io::Result<bool>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.healthy()?;
        let result =
            self.inner
                .change_expiration(key, expires_at, accept, |key, value, expires_at| {
                    let (wall, monotonic) = self.times()?;
                    let operation = if expires_at.is_some_and(|deadline| deadline <= monotonic) {
                        Operation::Delete { key }
                    } else {
                        Operation::Put {
                            key,
                            value,
                            expires_at: absolute_deadline(expires_at, wall, monotonic)?,
                        }
                    };
                    self.append(&[operation])
                })?;
        self.healthy()?;
        Ok(result)
    }

    pub fn update<R>(
        &self,
        key: K,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
    ) -> io::Result<R> {
        self.change(key, update).map(|(result, _)| result)
    }

    pub fn insert_if_absent(
        &self,
        key: K,
        value: V,
        expires_at: Option<Instant>,
    ) -> io::Result<bool> {
        // Return an unaccepted value through R so it is dropped after unlock.
        self.update(key, |entry| {
            if entry.is_some() {
                (Change::Keep, Some(value))
            } else {
                (Change::Put { value, expires_at }, None)
            }
        })
        .map(|unused| unused.is_none())
    }

    /// Take a value with a journaled deletion under the instance's Write or Sync
    /// contract. The key is owned for serialization.
    pub fn remove(&self, key: K) -> io::Result<Option<V>> {
        self.change(key, |_| (Change::Delete, ()))
            .map(|(_, old)| old)
    }

    /// Atomically replace owned values, as in [`Store::replace_many_owned`].
    /// A nonempty batch writes one ordinary transaction frame under the instance's
    /// Write or Sync contract before publication.
    /// Empty input checks journal health and appends no frame.
    pub fn replace_many_owned(&self, entries: Vec<(K, V)>) -> io::Result<()> {
        self.healthy()?;
        self.inner.replace_batch(entries, |items| {
            let operations: Vec<_> = items
                .iter()
                .map(|item| Operation::Put {
                    key: &item.input.0,
                    value: &item.input.1,
                    expires_at: None,
                })
                .collect();
            self.append(&operations)
        })?;
        self.healthy()
    }

    /// Atomically remove owned keys, as in [`Store::remove_many_owned`].
    /// One frame contains one tombstone per distinct submitted key, including
    /// missing and expired keys. Publication follows the instance's Write or Sync
    /// contract. Empty input only checks health.
    pub fn remove_many_owned(&self, keys: Vec<K>) -> io::Result<usize> {
        self.healthy()?;
        let live = self.inner.remove_batch(keys, |items| {
            let operations: Vec<_> = items
                .iter()
                .map(|item| Operation::Delete { key: &item.input })
                .collect();
            self.append(&operations)
        })?;
        self.healthy()?;
        Ok(live)
    }

    /// Commit all declared changes in a single checksummed record under the
    /// instance's Write or Sync contract before publication.
    pub fn transaction<const N: usize, R>(
        &self,
        keys: [K; N],
        update: impl FnOnce([Option<EntryRef<'_, V>>; N]) -> ([Change<V>; N], R),
    ) -> io::Result<R> {
        self.healthy()?;
        let result = self
            .inner
            .transact(
                keys,
                || self.healthy(),
                update,
                |keys, changes| {
                    let (wall, monotonic) = self.times()?;
                    let mut operations = Vec::with_capacity(N);
                    for (key, change) in keys.iter().zip(changes) {
                        if let Some(operation) = encode_operation(key, change, wall, monotonic)? {
                            operations.push(operation);
                        }
                    }
                    self.append(&operations)
                },
            )
            .map_err(|error| match error {
                TxError::Duplicate => {
                    io::Error::new(io::ErrorKind::InvalidInput, crate::DuplicateKey)
                }
                TxError::Commit(error) => error,
            })?;
        self.healthy()?;
        Ok(result)
    }

    /// Replace accumulated history with the current live state.
    ///
    /// This locks all shards while encoding and syncing. It is explicit because
    /// its latency and memory cost should be scheduled by the embedding host.
    pub fn checkpoint(&self) -> io::Result<()> {
        self.healthy()?;
        // This is the same global order used by transactions. The journal is
        // always acquired AFTER shard locks, including ordinary writes.
        let tables: Vec<_> = self.inner.shards.iter().map(|s| s.0.write()).collect();
        self.healthy()?;
        let (wall, monotonic) = self.times()?;
        let mut operations = Vec::new();
        for table in &tables {
            for record in &table.entries {
                if record
                    .expires_at
                    .is_some_and(|deadline| deadline <= monotonic)
                {
                    continue;
                }
                operations.push(Operation::Put {
                    key: &record.key,
                    value: &record.value,
                    expires_at: absolute_deadline(record.expires_at, wall, monotonic)?,
                });
            }
        }
        let bytes = postcard::to_stdvec(&operations).map_err(codec_error)?;
        self.journal.checkpoint(&bytes)
    }

    /// Reclaim expired resident data; logical expiry was already in the journal.
    pub fn sweep(&self, shard_budget: usize) -> io::Result<SweepStats> {
        self.healthy()?;
        Ok(self.inner.sweep(shard_budget))
    }

    /// Release spare in-memory table capacity, one shard at a time.
    ///
    /// This has the same blocking and later-regrowth costs as
    /// [`Store::shrink_to_fit`]. It changes no logical state or journal records;
    /// expired resident entries are retained until normal reclamation.
    pub fn shrink_to_fit(&self) -> io::Result<()> {
        self.healthy()?;
        self.inner.shrink_to_fit();
        Ok(())
    }

    pub fn resident_len(&self) -> io::Result<usize> {
        self.healthy()?;
        Ok(self.inner.resident_len())
    }

    fn change<R>(
        &self,
        key: K,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
    ) -> io::Result<(R, Option<V>)> {
        self.healthy()?;
        let result = self.inner.mutate(
            key,
            || self.healthy(),
            update,
            |key, change| {
                let (wall, monotonic) = self.times()?;
                let operation = encode_operation(key, change, wall, monotonic)?.unwrap();
                self.append(&[operation])
            },
        )?;
        self.healthy()?;
        Ok(result)
    }

    fn append(&self, operations: &[Operation<&K, &V>]) -> io::Result<()> {
        // Serialize before taking the global journal lock. Serialization failure
        // has not modified the journal and does not poison the store.
        self.healthy()?;
        #[cfg(target_os = "linux")]
        let bytes = self.journal.encode(operations).map_err(codec_error)?;
        #[cfg(not(target_os = "linux"))]
        let bytes = postcard::to_stdvec(operations).map_err(codec_error)?;
        self.journal.append(bytes)
    }

    fn healthy(&self) -> io::Result<()> {
        if self.journal.is_failed() {
            Err(io::Error::other(
                "persistence I/O failed; close and reopen the store",
            ))
        } else {
            Ok(())
        }
    }
}

// Postcard encodes a byte string and a sequence of u8 with the same
// length prefix and byte payload. The byte string serializer copies the
// contiguous payload in one call.
struct ByteSlice<'a>(&'a [u8]);

impl serde::Serialize for ByteSlice<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(self.0)
    }
}

impl<const SYNC: bool> PersistentStore<Vec<u8>, Vec<u8>, SYNC> {
    /// Insert owned permanent bytes, using the usual journal format and returning
    /// the previous live value. The key and value retain their native ownership.
    pub fn insert_bytes(&self, key: Vec<u8>, value: Vec<u8>) -> io::Result<Option<Vec<u8>>> {
        #[cfg(target_os = "linux")]
        if SYNC && let Committer::Parallel(p) = &self.journal {
            return self.blind_put(p, key, value, |k, v| {
                let capacity = k
                    .len()
                    .checked_add(v.len())
                    .and_then(|n| n.checked_add(3 + 2 * (usize::BITS as usize).div_ceil(7)))
                    .ok_or_else(|| invalid("byte transaction length overflow"))?;
                let mut frame = Vec::new();
                frame
                    .try_reserve_exact(capacity)
                    .map_err(io::Error::other)?;
                postcard::to_extend(
                    &[Operation::Put {
                        key: ByteSlice(k),
                        value: ByteSlice(v),
                        expires_at: None,
                    }][..],
                    frame,
                )
                .map_err(codec_error)
            });
        }
        self.healthy()?;
        let (_, old) = self.inner.mutate(
            key,
            || self.healthy(),
            |_| (Change::set(value), ()),
            |key, change| {
                let Change::Put { value, .. } = change else {
                    unreachable!()
                };
                self.times()?;
                #[cfg(target_os = "linux")]
                let prefix = self.journal.frame_prefix_len();
                #[cfg(not(target_os = "linux"))]
                let prefix = 0;
                // One put, its discriminant, two length prefixes and a None deadline.
                const MAX_OVERHEAD: usize = 3 + 2 * (usize::BITS as usize).div_ceil(7);
                let capacity = key
                    .len()
                    .checked_add(value.len())
                    .and_then(|len| len.checked_add(prefix + MAX_OVERHEAD))
                    .ok_or_else(|| invalid("byte transaction length overflow"))?;
                let mut frame = Vec::new();
                frame
                    .try_reserve_exact(capacity)
                    .map_err(io::Error::other)?;
                frame.resize(prefix, 0);
                let operations = [Operation::Put {
                    key: ByteSlice(key),
                    value: ByteSlice(value),
                    expires_at: None,
                }];
                let frame = postcard::to_extend(&operations[..], frame).map_err(codec_error)?;
                self.journal.append(frame)
            },
        )?;
        self.healthy()?;
        Ok(old)
    }
}

impl From<TooManyWriteKeys> for io::Error {
    fn from(error: TooManyWriteKeys) -> Self {
        Self::new(io::ErrorKind::InvalidInput, error)
    }
}

fn encode_operation<'a, K, V>(
    key: &'a K,
    change: &'a Change<V>,
    wall: SystemTime,
    monotonic: Instant,
) -> io::Result<Option<Operation<&'a K, &'a V>>> {
    match change {
        Change::Keep => Ok(None),
        Change::Delete => Ok(Some(Operation::Delete { key })),
        Change::Put { value, expires_at } => {
            if expires_at.is_some_and(|deadline| deadline <= monotonic) {
                Ok(Some(Operation::Delete { key }))
            } else {
                Ok(Some(Operation::Put {
                    key,
                    value,
                    expires_at: absolute_deadline(*expires_at, wall, monotonic)?,
                }))
            }
        }
    }
}

fn absolute_deadline(
    deadline: Option<Instant>,
    wall: SystemTime,
    monotonic: Instant,
) -> io::Result<Option<SystemTime>> {
    deadline
        .map(|deadline| {
            wall.checked_add(deadline.saturating_duration_since(monotonic))
                .ok_or_else(|| invalid("expiration exceeds the wall clock range"))
        })
        .transpose()
}

fn codec_error(error: postcard::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}
fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failure_during_an_admitted_update_suppresses_serialization() {
        check_admitted_failure::<true>();
        check_admitted_failure::<false>();
    }

    fn check_admitted_failure<const SYNC: bool>() {
        #[derive(Deserialize)]
        struct Probe;
        impl Serialize for Probe {
            fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
                panic!("serialization started after known I/O failure");
            }
        }

        let dir =
            std::env::temp_dir().join(format!("nazo-fail-encode-{SYNC}-{}", std::process::id()));
        let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
        journal.fail_writes();
        let store = PersistentStore::<_, _, SYNC> {
            #[cfg(target_os = "linux")]
            put_lanes: Box::default(),
            inner: Store::with_shards(0, 2),
            journal: Committer::new(journal),
            #[cfg(feature = "fixed-clock")]
            clock: None,
        };
        let original = std::fs::read(dir.join("state.wal")).unwrap();
        let error = store
            .update(1u8, |_| {
                std::thread::scope(|s| s.spawn(|| store.journal.append(vec![0])).join().unwrap())
                    .unwrap_err();
                (Change::set(Probe), ())
            })
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Other);
        assert_eq!(std::fs::read(dir.join("state.wal")).unwrap(), original);
        drop(store);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
