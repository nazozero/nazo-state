use crate::commit::Committer;
use crate::journal::Journal;
#[cfg(feature = "worker-wal")]
use crate::partitioned_commit::PartitionedCommitter;
use crate::store::TxError;
use crate::{Change, EntryRef, PreparedRead, Store, SweepStats, TooManyWriteKeys};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::borrow::Borrow;
use std::hash::Hash;
use std::io;
use std::path::Path;
use std::time::{Instant, SystemTime};

#[cfg(feature = "command-aof")]
mod indexed_aof;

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
    #[cfg(feature = "command-aof")]
    SetDeadline {
        key: K,
        expires_at: Option<SystemTime>,
    },
}

enum Format {
    Serial,
    #[cfg(feature = "worker-wal")]
    Worker,
}

#[cfg(feature = "command-aof")]
#[derive(PartialEq, Eq)]
enum CommandEncoding {
    None,
    Indexed,
    #[cfg(feature = "worker-wal")]
    Legacy,
}

enum Persistence {
    Serial(Committer),
    #[cfg(feature = "worker-wal")]
    Partitioned(Box<PartitionedCommitter>),
}

impl Persistence {
    #[inline]
    fn is_failed(&self) -> bool {
        match self {
            Self::Serial(journal) => journal.is_failed(),
            #[cfg(feature = "worker-wal")]
            Self::Partitioned(journal) => journal.is_failed(),
        }
    }

    fn append(&self, bytes: Vec<u8>) -> io::Result<()> {
        match self {
            Self::Serial(journal) => journal.append(bytes),
            #[cfg(feature = "worker-wal")]
            Self::Partitioned(journal) => journal.append(bytes),
        }
    }

    fn checkpoint(&self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Self::Serial(journal) => journal.checkpoint(bytes),
            #[cfg(feature = "worker-wal")]
            Self::Partitioned(journal) => journal.checkpoint(bytes),
        }
    }
}

/// A typed store whose successful mutations are synced before becoming visible.
///
/// Native values use Serde/Postcard only on the persistence path. Memory-only
/// stores do not require Serde. One journal serializes durable commits while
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
pub struct DurableStore<K, V> {
    inner: Store<K, V>,
    journal: Persistence,
    #[cfg(feature = "command-aof")]
    command_aof: CommandEncoding,
    #[cfg(feature = "fixed-clock")]
    clock: Option<crate::FixedClock>,
}

/// A prehashed durable-store read which still checks journal health on every call.
///
/// The query's `Hash`/`Eq` identity must remain stable, as with [`PreparedRead`].
/// Read callbacks execute under a shard read lock and must not re-enter the store.
pub struct DurablePreparedRead<'a, K, V, Q: ?Sized> {
    prepared: PreparedRead<'a, K, V, Q>,
    journal: &'a Persistence,
}
impl<K, V, Q: Eq + ?Sized> DurablePreparedRead<'_, K, V, Q>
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

impl<K, V> DurableStore<K, V>
where
    K: Eq + Hash + Serialize + DeserializeOwned,
    V: Serialize + DeserializeOwned,
{
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::open_with_shards(path, 256)
    }

    pub fn open_with_shards(path: impl AsRef<Path>, shards: usize) -> io::Result<Self> {
        let wall = SystemTime::now();
        let monotonic = Instant::now();
        Self::open_at(
            path,
            shards,
            wall,
            monotonic,
            Format::Serial,
            #[cfg(feature = "fixed-clock")]
            None,
        )
    }

    /// Open the command AOF format. TTL changes record a resolved absolute
    /// deadline and preserve the preceding value. The ordinary WAL has a
    /// different format header. This opens the length-delimited NZAOF002 format.
    #[cfg(feature = "command-aof")]
    pub fn open_aof_with_shards(path: impl AsRef<Path>, shards: usize) -> io::Result<Self> {
        let inner = Store::with_shards(0, shards);
        let (wall, monotonic) = (SystemTime::now(), Instant::now());
        let journal = indexed_aof::open(path.as_ref(), &inner, wall, monotonic)?;
        Ok(Self {
            inner,
            journal: Persistence::Serial(Committer::new(journal)),
            command_aof: CommandEncoding::Indexed,
            #[cfg(feature = "fixed-clock")]
            clock: None,
        })
    }

    /// Open command AOF on independent journal lanes. The directory has its
    /// own format identity, distinct from the materialized-after-image WAL.
    #[cfg(all(feature = "command-aof", feature = "worker-wal"))]
    pub fn open_partitioned_aof_with_shards(
        path: impl AsRef<Path>,
        shards: usize,
    ) -> io::Result<Self> {
        let (wall, monotonic) = (SystemTime::now(), Instant::now());
        // Replay TTL updates before filtering for expiry. A later persisted
        // renewal can keep the original image alive beyond its first deadline.
        let mut entries = std::collections::HashMap::<K, (V, Option<SystemTime>)>::new();
        let replay = |bytes: &[u8]| {
            for operation in decode_operations::<K, V>(bytes)? {
                match operation {
                    Operation::Put {
                        key,
                        value,
                        expires_at,
                    } => {
                        entries.insert(key, (value, expires_at));
                    }
                    Operation::Delete { key } => {
                        entries.remove(&key);
                    }
                    Operation::SetDeadline { key, expires_at } => {
                        let entry = entries.get_mut(&key).ok_or_else(|| {
                            invalid("AOF deadline is missing its preceding value")
                        })?;
                        entry.1 = expires_at;
                    }
                }
            }
            Ok(())
        };
        let journal = Persistence::Partitioned(Box::new(PartitionedCommitter::open_aof(
            path.as_ref(),
            replay,
        )?));
        let inner = Store::with_shards(0, shards);
        for (key, (value, deadline)) in entries {
            restore_entry(&inner, key, value, deadline, wall, monotonic)?;
        }
        Ok(Self {
            inner,
            journal,
            command_aof: CommandEncoding::Legacy,
            #[cfg(feature = "fixed-clock")]
            clock: None,
        })
    }

    /// Experimental four-lane V3 format. Each transaction remains one record.
    /// Reopen explicitly. Existing serial and V2 directories require their
    /// original reader and are never silently converted.
    #[cfg(feature = "worker-wal")]
    pub fn open_partitioned_with_shards(path: impl AsRef<Path>, shards: usize) -> io::Result<Self> {
        Self::open_at(
            path,
            shards,
            SystemTime::now(),
            Instant::now(),
            Format::Worker,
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
        Self::open_at(path, shards, wall, monotonic, Format::Serial, Some(clock))
    }

    fn open_at(
        path: impl AsRef<Path>,
        shards: usize,
        wall: SystemTime,
        monotonic: Instant,
        format: Format,
        #[cfg(feature = "fixed-clock")] clock: Option<crate::FixedClock>,
    ) -> io::Result<Self> {
        let inner = Store::with_shards(0, shards);
        let replay = |bytes: &[u8]| {
            for operation in decode_operations::<K, V>(bytes)? {
                match operation {
                    Operation::Put {
                        key,
                        value,
                        expires_at,
                    } => restore_entry(&inner, key, value, expires_at, wall, monotonic)?,
                    Operation::Delete { key } => {
                        inner.remove(&key);
                    }
                    #[cfg(feature = "command-aof")]
                    Operation::SetDeadline { .. } => return Err(invalid("AOF command in a WAL")),
                }
            }
            Ok(())
        };
        let journal = match format {
            Format::Serial => {
                Persistence::Serial(Committer::new(Journal::open(path.as_ref(), replay)?))
            }
            #[cfg(feature = "worker-wal")]
            Format::Worker => Persistence::Partitioned(Box::new(PartitionedCommitter::open(
                path.as_ref(),
                replay,
            )?)),
        };
        Ok(Self {
            inner,
            journal,
            #[cfg(feature = "command-aof")]
            command_aof: CommandEncoding::None,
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
    pub fn prepare_read<'a, Q>(&'a self, key: &'a Q) -> DurablePreparedRead<'a, K, V, Q>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        DurablePreparedRead {
            prepared: self.inner.prepare_read(key),
            journal: &self.journal,
        }
    }

    pub fn insert(&self, key: K, value: V) -> io::Result<Option<V>> {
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
    /// journal record preserves the change for recovery; an elapsed new deadline
    /// uses Delete. Publication follows sync and never relies on an older incarnation.
    pub fn set_expiration<Q>(&self, key: &Q, expires_at: Option<Instant>) -> io::Result<bool>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.healthy()?;
        let result = self
            .inner
            .change_expiration(key, expires_at, |key, value, expires_at| {
                let (wall, monotonic) = self.times()?;
                #[cfg(feature = "command-aof")]
                if self.command_aof != CommandEncoding::None
                    && !expires_at.is_some_and(|deadline| deadline <= monotonic)
                {
                    return self.append(&[Operation::SetDeadline {
                        key,
                        expires_at: absolute_deadline(expires_at, wall, monotonic)?,
                    }]);
                }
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

    /// Take a value with a durable deletion. The key is owned for serialization.
    pub fn remove(&self, key: K) -> io::Result<Option<V>> {
        self.change(key, |_| (Change::Delete, ()))
            .map(|(_, old)| old)
    }

    /// Atomically replace owned values, as in [`Store::replace_many_owned`].
    /// A nonempty batch syncs one ordinary transaction frame before publication.
    /// Empty input checks journal health and appends no frame.
    pub fn replace_many_owned(&self, entries: Vec<(K, V)>) -> io::Result<()> {
        self.healthy()?;
        self.inner.replace_batch(entries, |items| {
            let operations: Vec<_> = items
                .iter()
                .map(|(key, value)| Operation::Put {
                    key,
                    value,
                    expires_at: None,
                })
                .collect();
            self.append(&operations)
        })?;
        self.healthy()
    }

    /// Atomically remove owned keys, as in [`Store::remove_many_owned`].
    /// One synced frame contains one tombstone per distinct submitted key,
    /// including missing and expired keys. Empty input only checks health.
    pub fn remove_many_owned(&self, keys: Vec<K>) -> io::Result<usize> {
        self.healthy()?;
        let live = self.inner.remove_batch(keys, |items| {
            let operations: Vec<_> = items.iter().map(|key| Operation::Delete { key }).collect();
            self.append(&operations)
        })?;
        self.healthy()?;
        Ok(live)
    }

    /// Commit all declared changes in a single checksummed, synced record.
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
        let bytes = self.encode(&operations)?;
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
        let bytes = self.encode(operations)?;
        self.journal.append(bytes)
    }

    fn encode(&self, operations: &[Operation<&K, &V>]) -> io::Result<Vec<u8>> {
        #[cfg(feature = "command-aof")]
        if self.command_aof == CommandEncoding::Indexed {
            return indexed_aof::encode(operations);
        }
        postcard::to_stdvec(operations).map_err(codec_error)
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

fn decode_operations<K: DeserializeOwned, V: DeserializeOwned>(
    bytes: &[u8],
) -> io::Result<Vec<Operation<K, V>>> {
    let (operations, remaining) = postcard::take_from_bytes(bytes).map_err(codec_error)?;
    if !remaining.is_empty() {
        return Err(invalid("journal payload contains trailing bytes"));
    }
    Ok(operations)
}

fn restore_entry<K: Eq + Hash, V>(
    store: &Store<K, V>,
    key: K,
    value: V,
    expires_at: Option<SystemTime>,
    wall: SystemTime,
    monotonic: Instant,
) -> io::Result<()> {
    match expires_at {
        None => {
            store.insert(key, value);
        }
        Some(deadline) => match deadline.duration_since(wall) {
            Ok(remaining) if !remaining.is_zero() => {
                let deadline = monotonic.checked_add(remaining).ok_or_else(|| {
                    invalid("recovered deadline exceeds the monotonic clock range")
                })?;
                store.insert_until(key, value, deadline);
            }
            _ => {
                store.remove(&key);
            }
        },
    }
    Ok(())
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
        #[derive(Deserialize)]
        struct Probe;
        impl Serialize for Probe {
            fn serialize<S: serde::Serializer>(&self, _: S) -> Result<S::Ok, S::Error> {
                panic!("serialization started after known I/O failure");
            }
        }

        let dir = std::env::temp_dir().join(format!("nazo-fail-encode-{}", std::process::id()));
        let mut journal = Journal::open(&dir, |_| Ok(())).unwrap();
        journal.fail_writes();
        let store = DurableStore {
            inner: Store::with_shards(0, 2),
            journal: Persistence::Serial(Committer::new(journal)),
            #[cfg(feature = "command-aof")]
            command_aof: CommandEncoding::None,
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
