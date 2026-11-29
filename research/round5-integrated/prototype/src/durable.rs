//! Existing synchronous framing + a payload-origin/lifecycle projection.
//! This is a separate contribution from the routing/expiry witness pair.
use crate::journal::Journal;
use crate::lifecycle::{Replay, ReplayOp};
use crate::store::TxError;
use crate::{Change, EntryRef, Store, SweepStats};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::borrow::Borrow;
use std::hash::Hash;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const SCHEMA: u64 = 0x524f554e44354c43;

struct Native<V> {
    origin: u64,
    value: V,
}
struct CommitState {
    journal: Journal,
    last_tx: u64,
}

#[derive(Serialize, Deserialize)]
enum Op<K> {
    Put {
        key: K,
        payload: Vec<u8>,
        deadline: Option<u64>,
    },
    Renew {
        key: K,
        origin: u64,
        deadline: Option<u64>,
    },
    Delete {
        key: K,
    },
}
#[derive(Serialize, Deserialize)]
struct Frame<K> {
    schema: u64,
    tx: u64,
    ops: Vec<Op<K>>,
}

/// Sync-before-visibility experimental store. Payloads must use a stable codec
/// and schema. Lazy recovery admits complete, checksum-valid frames produced by
/// that codec: it does not deserialize obsolete payloads to detect historical
/// schema-invalid values. Framing/checksum/operation metadata are always checked.
/// A wall clock trustworthy across restarts is required, as for the baseline.
/// Store's no-reentry and nonpanicking Hash/Eq/destructor rules apply.
/// Serialization must not mutate stored values or re-enter the store.
pub struct DurableStore<K, V, const H: u8 = 0> {
    inner:
        Store<K, Native<V>, std::collections::hash_map::RandomState, true, false, false, false, H>,
    commit: Mutex<CommitState>,
    failed: AtomicBool,
}

impl<K: Eq + Hash + Serialize + DeserializeOwned, V: Serialize + DeserializeOwned, const H: u8>
    DurableStore<K, V, H>
{
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        Self::open_with_shards(path, 256)
    }
    pub fn open_with_shards(path: impl AsRef<Path>, shards: usize) -> io::Result<Self> {
        let mut replay = Replay::<K, Vec<u8>>::new();
        let journal = Journal::open(path.as_ref(), |bytes| {
            let (frame, rest): (Frame<K>, _) = postcard::take_from_bytes(bytes).map_err(codec)?;
            if !rest.is_empty() || frame.schema != SCHEMA {
                return Err(invalid("unknown lifecycle frame schema or trailing bytes"));
            }
            let ops = frame
                .ops
                .into_iter()
                .map(|op| match op {
                    Op::Put {
                        key,
                        payload,
                        deadline,
                    } => ReplayOp::Put {
                        key,
                        payload,
                        deadline,
                    },
                    Op::Renew {
                        key,
                        origin,
                        deadline,
                    } => ReplayOp::Renew {
                        key,
                        incarnation: origin,
                        deadline,
                    },
                    Op::Delete { key } => ReplayOp::Delete { key },
                })
                .collect();
            replay.apply_frame(frame.tx, ops).map_err(io::Error::other)
        })?;
        let last_tx = replay.last_transaction();
        let inner = Store::with_shards(0, shards);
        let wall = wall_ticks()?;
        let monotonic = Instant::now();
        for (key, resident) in replay.into_live(wall) {
            let (value, rest): (V, _) =
                postcard::take_from_bytes(&resident.payload).map_err(codec)?;
            if !rest.is_empty() {
                return Err(invalid("payload has trailing bytes"));
            }
            let value = Native {
                origin: resident.incarnation,
                value,
            };
            match resident.deadline {
                None => {
                    inner.insert(key, value);
                }
                Some(d) => {
                    let deadline = monotonic
                        .checked_add(Duration::from_nanos(d - wall))
                        .ok_or_else(|| invalid("recovered deadline overflow"))?;
                    inner.insert_until(key, value, deadline);
                }
            }
        }
        Ok(Self {
            inner,
            commit: Mutex::new(CommitState { journal, last_tx }),
            failed: AtomicBool::new(false),
        })
    }

    fn healthy(&self) -> io::Result<()> {
        if self.failed.load(Ordering::Acquire) {
            Err(io::Error::other("I/O failed; reopen the durable store"))
        } else {
            Ok(())
        }
    }
    pub fn read<Q: Eq + Hash + ?Sized, R>(
        &self,
        key: &Q,
        read: impl FnOnce(Option<&V>) -> R,
    ) -> io::Result<R>
    where
        K: Borrow<Q>,
    {
        self.inner.read(key, |v| {
            self.healthy()?;
            Ok(read(v.map(|v| &v.value)))
        })
    }

    fn append<const N: usize>(
        &self,
        keys: [&K; N],
        changes: &mut [Change<Native<V>>; N],
        origins: [Option<u64>; N],
    ) -> io::Result<()> {
        self.healthy()?;
        let wall = wall_ticks()?;
        let mono = Instant::now();
        let mut ops = Vec::with_capacity(N);
        for i in 0..N {
            let key = keys[i];
            match &changes[i] {
                Change::Keep => {}
                Change::Delete => ops.push(Op::Delete { key }),
                Change::Put { value, expires_at } => ops.push(Op::Put {
                    key,
                    payload: postcard::to_stdvec(&value.value).map_err(codec)?,
                    deadline: absolute(*expires_at, wall, mono)?,
                }),
                Change::Renew(deadline) => ops.push(Op::Renew {
                    key,
                    origin: origins[i].ok_or_else(|| invalid("renewal has no live origin"))?,
                    deadline: absolute(*deadline, wall, mono)?,
                }),
            }
        }
        if ops.is_empty() {
            return Ok(());
        }
        let mut commit = self.commit.lock();
        self.healthy()?;
        let tx = commit
            .last_tx
            .checked_add(1)
            .ok_or_else(|| invalid("transaction generation exhausted"))?;
        let bytes = postcard::to_stdvec(&Frame {
            schema: SCHEMA,
            tx,
            ops,
        })
        .map_err(codec)?;
        if let Err(e) = commit
            .journal
            .append_batch(std::iter::once(bytes.as_slice()))
        {
            self.failed.store(true, Ordering::Release);
            return Err(e);
        }
        commit.last_tx = tx;
        for change in changes {
            if let Change::Put { value, .. } = change {
                value.origin = tx;
            }
        }
        Ok(())
    }

    fn mutate<R>(
        &self,
        key: K,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
    ) -> io::Result<(R, Option<V>)> {
        self.healthy()?;
        let origin = std::cell::Cell::new(None);
        let (result, old) = self.inner.mutate(
            key,
            |entry| {
                origin.set(entry.map(|e| e.value.origin));
                let (change, result) = update(entry.map(|e| EntryRef {
                    value: &e.value.value,
                    expires_at: e.expires_at,
                }));
                (tag(change), result)
            },
            |key, change| self.append([key], std::array::from_mut(change), [origin.get()]),
        )?;
        self.healthy()?;
        Ok((result, old.map(|v| v.value)))
    }
    pub fn insert(&self, key: K, value: V) -> io::Result<Option<V>> {
        self.mutate(key, |_| (Change::set(value), ()))
            .map(|(_, v)| v)
    }
    pub fn insert_until(&self, key: K, value: V, deadline: Instant) -> io::Result<Option<V>> {
        self.mutate(key, |_| (Change::until(value, deadline), ()))
            .map(|(_, v)| v)
    }
    pub fn update<R>(
        &self,
        key: K,
        update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R),
    ) -> io::Result<R> {
        self.mutate(key, update).map(|(r, _)| r)
    }
    pub fn renew(&self, key: K, deadline: Option<Instant>) -> io::Result<bool> {
        self.update(key, |e| (Change::Renew(deadline), e.is_some()))
    }
    pub fn remove(&self, key: K) -> io::Result<Option<V>> {
        self.mutate(key, |_| (Change::Delete, ())).map(|(_, v)| v)
    }

    pub fn transaction<const N: usize, R>(
        &self,
        keys: [K; N],
        update: impl FnOnce([Option<EntryRef<'_, V>>; N]) -> ([Change<V>; N], R),
    ) -> io::Result<R> {
        self.healthy()?;
        let origins = std::cell::Cell::new([None; N]);
        let result = self
            .inner
            .transact(
                keys,
                |entries| {
                    origins.set(entries.map(|e| e.map(|v| v.value.origin)));
                    let (changes, result) = update(entries.map(|e| {
                        e.map(|v| EntryRef {
                            value: &v.value.value,
                            expires_at: v.expires_at,
                        })
                    }));
                    (changes.map(tag), result)
                },
                |keys, changes| self.append(keys.each_ref(), changes, origins.get()),
            )
            .map_err(|e| match e {
                TxError::Duplicate => {
                    io::Error::new(io::ErrorKind::InvalidInput, crate::DuplicateKey)
                }
                TxError::Commit(e) => e,
            })?;
        self.healthy()?;
        Ok(result)
    }
    pub fn sweep(&self, budget: usize) -> io::Result<SweepStats> {
        self.healthy()?;
        Ok(self.inner.sweep(budget))
    }
    pub fn resident_len(&self) -> io::Result<usize> {
        self.healthy()?;
        Ok(self.inner.resident_len())
    }
}

fn tag<V>(change: Change<V>) -> Change<Native<V>> {
    match change {
        Change::Keep => Change::Keep,
        Change::Delete => Change::Delete,
        Change::Renew(d) => Change::Renew(d),
        Change::Put { value, expires_at } => Change::Put {
            value: Native { origin: 0, value },
            expires_at,
        },
    }
}
fn wall_ticks() -> io::Result<u64> {
    u64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos(),
    )
    .map_err(|_| invalid("wall time exceeds u64 nanoseconds"))
}
fn absolute(deadline: Option<Instant>, wall: u64, now: Instant) -> io::Result<Option<u64>> {
    deadline
        .map(|d| {
            u64::try_from(d.saturating_duration_since(now).as_nanos())
                .ok()
                .and_then(|n| wall.checked_add(n))
                .ok_or_else(|| invalid("deadline exceeds u64 nanoseconds"))
        })
        .transpose()
}
fn codec(e: postcard::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, e)
}
fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_real_file_append_cannot_publish_or_allow_new_reads() {
        let path =
            std::env::temp_dir().join(format!("round5-failed-append-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        let store = DurableStore::<u64, u64>::open(&path).unwrap();
        store.insert(1, 7).unwrap();
        store.commit.lock().journal.fail_writes();
        assert!(store.insert(1, 9).is_err());
        assert!(store.read(&1, |v| v.copied()).is_err());
        assert_eq!(store.inner.read(&1, |v| v.map(|v| v.value)), Some(7));
        assert!(store.renew(1, None).is_err());
        drop(store);
        let reopened = DurableStore::<u64, u64>::open(&path).unwrap();
        assert_eq!(reopened.read(&1, |v| v.copied()).unwrap(), Some(7));
        drop(reopened);
        std::fs::remove_dir_all(path).unwrap();
    }
}
