use crate::commit::Committer;
use crate::journal::Journal;
use crate::store::TxError;
use crate::{Change, EntryRef, PreparedRead, Store, SweepStats};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::borrow::Borrow;
use std::hash::Hash;
use std::io;
use std::path::Path;
use std::time::{Instant, SystemTime};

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
/// the journal. Serialization must not mutate stored values.
pub struct DurableStore<K, V> {
    inner: Store<K, V>,
    journal: Committer,
}

/// A prehashed durable-store read which still checks journal health on every call.
///
/// The query's `Hash`/`Eq` identity must remain stable, as with [`PreparedRead`].
/// Read callbacks execute under a shard read lock and must not re-enter the store.
pub struct DurablePreparedRead<'a, K, V, Q: ?Sized> {
    prepared: PreparedRead<'a, K, V, Q>,
    journal: &'a Committer,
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
        let inner = Store::with_shards(0, shards);
        let wall = SystemTime::now();
        let monotonic = Instant::now();
        let journal = Journal::open(path.as_ref(), |bytes| {
            let (operations, remaining): (Vec<Operation<K, V>>, _) =
                postcard::take_from_bytes(bytes).map_err(codec_error)?;
            if !remaining.is_empty() {
                return Err(invalid("journal payload contains trailing bytes"));
            }
            for operation in operations {
                match operation {
                    Operation::Put {
                        key,
                        value,
                        expires_at,
                    } => {
                        match expires_at {
                            None => {
                                inner.insert(key, value);
                            }
                            Some(deadline) => match deadline.duration_since(wall) {
                                Ok(remaining) if !remaining.is_zero() => {
                                    let deadline = monotonic.checked_add(remaining)
                                        .ok_or_else(|| invalid("recovered deadline exceeds the monotonic clock range"))?;
                                    inner.insert_until(key, value, deadline);
                                }
                                _ => {
                                    inner.remove(&key);
                                }
                            },
                        }
                    }
                    Operation::Delete { key } => {
                        inner.remove(&key);
                    }
                }
            }
            Ok(())
        })?;
        Ok(Self {
            inner,
            journal: Committer::new(journal),
        })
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
    /// synced Put preserves the value for recovery; an elapsed new deadline uses
    /// Delete. Publication follows sync and never relies on an older incarnation.
    pub fn set_expiration<Q>(&self, key: &Q, expires_at: Option<Instant>) -> io::Result<bool>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.healthy()?;
        let result = self
            .inner
            .change_expiration(key, expires_at, |key, value, expires_at| {
                let operation = encode_put(key, value, expires_at, &mut read_clocks)?;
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

    /// Commit all declared changes in a single checksummed, synced record.
    pub fn transaction<const N: usize, R>(
        &self,
        keys: [K; N],
        update: impl FnOnce([Option<EntryRef<'_, V>>; N]) -> ([Change<V>; N], R),
    ) -> io::Result<R> {
        self.healthy()?;
        let result = self
            .inner
            .transact(keys, update, |keys, changes| {
                let operations = encode_transaction(keys, changes, read_clocks)?;
                self.append(&operations)
            })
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
        let wall = SystemTime::now();
        let monotonic = Instant::now();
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
        let result = self.inner.mutate(key, update, |key, change| {
            let operation = encode_operation(key, change, &mut read_clocks)?.unwrap();
            self.append(&[operation])
        })?;
        self.healthy()?;
        Ok(result)
    }

    fn append(&self, operations: &[Operation<&K, &V>]) -> io::Result<()> {
        // Serialize before taking the global journal lock. Serialization failure
        // has not modified the journal and does not poison the store.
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

fn read_clocks() -> (SystemTime, Instant) {
    (SystemTime::now(), Instant::now())
}

fn encode_transaction<'a, K, V, const N: usize>(
    keys: &'a [K; N],
    changes: &'a [Change<V>; N],
    mut sample: impl FnMut() -> (SystemTime, Instant),
) -> io::Result<Vec<Operation<&'a K, &'a V>>> {
    // One shared pair for timed changes; untimed transactions never sample it.
    let mut clocks = None;
    let mut clock = || *clocks.get_or_insert_with(&mut sample);
    let mut operations = Vec::with_capacity(N);
    for (key, change) in keys.iter().zip(changes) {
        if let Some(operation) = encode_operation(key, change, &mut clock)? {
            operations.push(operation);
        }
    }
    Ok(operations)
}

fn encode_operation<'a, K, V>(
    key: &'a K,
    change: &'a Change<V>,
    clock: &mut impl FnMut() -> (SystemTime, Instant),
) -> io::Result<Option<Operation<&'a K, &'a V>>> {
    match change {
        Change::Keep => Ok(None),
        Change::Delete => Ok(Some(Operation::Delete { key })),
        Change::Put { value, expires_at } => encode_put(key, value, *expires_at, clock).map(Some),
    }
}

fn encode_put<'a, K, V>(
    key: &'a K,
    value: &'a V,
    expires_at: Option<Instant>,
    clock: &mut impl FnMut() -> (SystemTime, Instant),
) -> io::Result<Operation<&'a K, &'a V>> {
    let expires_at = match expires_at {
        None => None,
        Some(deadline) => {
            let (wall, monotonic) = clock();
            if deadline <= monotonic {
                return Ok(Operation::Delete { key });
            }
            absolute_deadline(Some(deadline), wall, monotonic)?
        }
    };
    Ok(Operation::Put {
        key,
        value,
        expires_at,
    })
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
    use std::cell::Cell;
    use std::time::Duration;

    #[test]
    fn untimed_encoding_never_reads_clocks_and_keeps_wire_bytes() {
        let key = 7_u64;
        let value = 9_u64;
        let mut no_clock = || panic!("untimed encoding sampled a clock");
        let put = Change::set(value);
        let encoded = encode_operation(&key, &put, &mut no_clock)
            .unwrap()
            .unwrap();
        assert_eq!(
            postcard::to_stdvec(&[encoded][..]).unwrap(),
            [1, 0, 7, 9, 0]
        );
        let deleted = encode_operation(&key, &Change::<u64>::Delete, &mut no_clock)
            .unwrap()
            .unwrap();
        assert_eq!(postcard::to_stdvec(&[deleted][..]).unwrap(), [1, 1, 7]);
        assert!(
            encode_operation(&key, &Change::<u64>::Keep, &mut no_clock)
                .unwrap()
                .is_none()
        );

        // The same helper is used by set_expiration(key, None).
        let cancelled = encode_put(&key, &value, None, &mut no_clock).unwrap();
        assert_eq!(
            postcard::to_stdvec(&[cancelled][..]).unwrap(),
            [1, 0, 7, 9, 0]
        );

        let keys = [7_u64, 8, 10];
        let changes = [Change::set(value), Change::Delete, Change::Keep];
        let operations = encode_transaction(&keys, &changes, no_clock).unwrap();
        assert_eq!(
            postcard::to_stdvec(&operations).unwrap(),
            [2, 0, 7, 9, 0, 1, 8]
        );
    }

    #[test]
    fn timed_transaction_uses_one_pair_and_preserves_expired_deletion() {
        let wall = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000);
        let monotonic = Instant::now();
        let samples = Cell::new(0);
        let keys = [1_u64, 2, 3, 4, 5];
        let changes = [
            Change::set(10_u64),
            Change::until(20, monotonic + Duration::from_secs(2)),
            Change::Keep,
            Change::until(40, monotonic + Duration::from_secs(4)),
            Change::until(50, monotonic),
        ];
        let operations = encode_transaction(&keys, &changes, || {
            samples.set(samples.get() + 1);
            // A second sample would make the later values expired.
            let drift = Duration::from_secs((samples.get() - 1) * 10);
            (wall + drift, monotonic + drift)
        })
        .unwrap();
        assert_eq!(samples.get(), 1);
        assert_eq!(operations.len(), 4);
        assert!(matches!(
            operations[0],
            Operation::Put {
                expires_at: None,
                ..
            }
        ));
        for (index, seconds) in [(1, 2), (2, 4)] {
            assert!(matches!(
                operations[index],
                Operation::Put { expires_at: Some(deadline), .. }
                    if deadline == wall + Duration::from_secs(seconds)
            ));
        }
        assert!(matches!(operations[3], Operation::Delete { key: &5 }));
        let bytes = postcard::to_stdvec(&operations).unwrap();
        let recovered: Vec<Operation<u64, u64>> = postcard::from_bytes(&bytes).unwrap();
        assert!(matches!(
            recovered[2],
            Operation::Put { key: 4, value: 40, expires_at: Some(deadline) }
                if deadline == wall + Duration::from_secs(4)
        ));
    }

    #[test]
    fn wall_overflow_still_fails_encoding_but_expired_values_stay_deletions() {
        // Find this platform's largest whole-second SystemTime without assuming
        // a particular libc representation. One further second must overflow.
        let mut low = 0_u64;
        let mut high = u64::MAX;
        while low < high {
            let mid = low + (high - low) / 2 + 1;
            if SystemTime::UNIX_EPOCH
                .checked_add(Duration::from_secs(mid))
                .is_some()
            {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        let wall = SystemTime::UNIX_EPOCH
            .checked_add(Duration::from_secs(low))
            .unwrap();
        assert!(wall.checked_add(Duration::from_secs(1)).is_none());
        let monotonic = Instant::now();
        let keys = [1_u64, 2];
        let changes = [
            Change::set(10_u64),
            Change::until(20, monotonic + Duration::from_secs(1)),
        ];
        let error = encode_transaction(&keys, &changes, || (wall, monotonic))
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "expiration exceeds the wall clock range");

        let expired = Change::until(20_u64, monotonic);
        let encoded = encode_operation(&keys[1], &expired, &mut || (wall, monotonic))
            .unwrap()
            .unwrap();
        assert_eq!(postcard::to_stdvec(&[encoded][..]).unwrap(), [1, 1, 2]);
    }
}
