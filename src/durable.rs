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
    /// `None` cancels expiration; absent or expired entries return false. The
    /// existing value is serialized in a complete synced Put before publication,
    /// so recovery never depends on retaining an older expired incarnation.
    pub fn set_expiration<Q>(&self, key: &Q, expires_at: Option<Instant>) -> io::Result<bool>
    where
        K: Borrow<Q>,
        Q: Eq + Hash + ?Sized,
    {
        self.healthy()?;
        let result = self
            .inner
            .change_expiration(key, expires_at, |key, value, expires_at| {
                let operation = encode_put(key, value, expires_at, &mut None)?;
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
                let mut clocks = None;
                let mut operations = Vec::with_capacity(N);
                for (key, change) in keys.iter().zip(changes) {
                    if let Some(operation) = encode_operation(key, change, &mut clocks)? {
                        operations.push(operation);
                    }
                }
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
            let operation = encode_operation(key, change, &mut None)?.unwrap();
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

fn encode_operation<'a, K, V>(
    key: &'a K,
    change: &'a Change<V>,
    clocks: &mut Option<(SystemTime, Instant)>,
) -> io::Result<Option<Operation<&'a K, &'a V>>> {
    match change {
        Change::Keep => Ok(None),
        Change::Delete => Ok(Some(Operation::Delete { key })),
        Change::Put { value, expires_at } => encode_put(key, value, *expires_at, clocks).map(Some),
    }
}

fn encode_put<'a, K, V>(
    key: &'a K,
    value: &'a V,
    expires_at: Option<Instant>,
    clocks: &mut Option<(SystemTime, Instant)>,
) -> io::Result<Operation<&'a K, &'a V>> {
    let expires_at = if let Some(deadline) = expires_at {
        let (wall, monotonic) = *clocks.get_or_insert_with(|| (SystemTime::now(), Instant::now()));
        if deadline <= monotonic {
            return Ok(Operation::Delete { key });
        }
        absolute_deadline(Some(deadline), wall, monotonic)?
    } else {
        None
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
    use super::{Operation, encode_operation};
    use crate::Change;
    use std::time::{Duration, Instant};

    #[test]
    fn untimed_encoding_needs_no_clock_pair_and_ttls_share_one() {
        let mut clocks = None;
        let untimed = Change::set(7);
        assert!(matches!(
            encode_operation(&1, &untimed, &mut clocks).unwrap(),
            Some(Operation::Put {
                expires_at: None,
                ..
            })
        ));
        assert!(clocks.is_none());
        let delete = Change::<u64>::Delete;
        assert!(matches!(
            encode_operation(&2, &delete, &mut clocks).unwrap(),
            Some(Operation::Delete { .. })
        ));
        assert!(clocks.is_none());
        let deadline = Instant::now() + Duration::from_secs(60);
        let timed = Change::until(8, deadline);
        let Some(Operation::Put {
            expires_at: first, ..
        }) = encode_operation(&1, &timed, &mut clocks).unwrap()
        else {
            panic!("expected put")
        };
        let pair = clocks.unwrap();
        let Some(Operation::Put {
            expires_at: second, ..
        }) = encode_operation(&2, &timed, &mut clocks).unwrap()
        else {
            panic!("expected put")
        };
        assert_eq!(clocks, Some(pair));
        assert_eq!(first, second);
    }
}
