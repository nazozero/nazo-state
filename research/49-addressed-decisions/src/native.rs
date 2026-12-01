//! Native values are held in process. The durable key is its canonical encoding.
//! All requests on a handle have exclusive access; this layer models semantics,
//! not concurrent admission or the cost of the production read path.
use crate::Disk;
use std::collections::BTreeMap;
use std::io;
use std::marker::PhantomData;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Within a schema, key encodings must be stable and equal iff native keys are
/// equal. Value encodings must round-trip all durable application state. Decoders
/// must consume the full input. Changing these meanings requires a new schema.
/// Individual key checks can refute, but cannot establish, these laws for user code.
pub trait Codec<K, V> {
    const SCHEMA: u64;
    fn encode_key(&self, key: &K) -> io::Result<Vec<u8>>;
    fn decode_key(&self, raw: &[u8]) -> io::Result<K>;
    fn encode_value(&self, value: &V) -> io::Result<Vec<u8>>;
    fn decode_value(&self, raw: &[u8]) -> io::Result<V>;
}

/// UTC duration since the Unix epoch. Implementations must be nondecreasing
/// within one open handle. Recovery samples wall time again.
pub trait Clock {
    fn now(&self) -> Duration;
}

pub struct SteadyClock {
    wall: Duration,
    monotonic: Instant,
}

impl SteadyClock {
    fn start() -> io::Result<Self> {
        let wall = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?;
        Ok(Self {
            wall,
            monotonic: Instant::now(),
        })
    }
}

impl Clock for SteadyClock {
    fn now(&self) -> Duration {
        self.wall.saturating_add(self.monotonic.elapsed())
    }
}

pub enum Change<V> {
    Keep,
    Put(V, Option<Duration>),
    Delete,
}

pub struct View<'a, V> {
    pub value: &'a V,
    pub expires_at: Option<Duration>,
}

struct Cell<V> {
    value: V,
    expiry: Option<Duration>,
}

impl<V> Cell<V> {
    fn visible(&self, now: Duration) -> bool {
        self.expiry.is_none_or(|deadline| now < deadline)
    }
}

pub struct Native<K, V, C, T = SteadyClock> {
    disk: Disk,
    codec: C,
    clock: T,
    // Keys and live/expired decoded values accessed since open. Misses are not cached.
    cache: BTreeMap<Vec<u8>, Cell<V>>,
    poisoned: bool,
    key_type: PhantomData<fn(&K)>,
}

impl<K: Eq, V, C: Codec<K, V>> Native<K, V, C> {
    pub fn create(path: &Path, leaves: u32, codec: C) -> io::Result<Self> {
        Self::create_with_clock(path, leaves, codec, SteadyClock::start()?)
    }

    pub fn open(path: &Path, leaves: u32, codec: C) -> io::Result<Self> {
        Self::open_with_clock(path, leaves, codec, SteadyClock::start()?)
    }
}

impl<K: Eq, V, C: Codec<K, V>, T: Clock> Native<K, V, C, T> {
    pub fn create_with_clock(path: &Path, leaves: u32, codec: C, clock: T) -> io::Result<Self> {
        Ok(Self::attach(
            Disk::create(path, leaves, C::SCHEMA)?,
            codec,
            clock,
        ))
    }

    /// Validate all selected key/value encodings during the disk format scan.
    /// Discard those temporary native objects. A first accessed value is decoded
    /// again into the resident cache, subsequent native borrows reuse that object.
    pub fn open_with_clock(path: &Path, leaves: u32, codec: C, clock: T) -> io::Result<Self> {
        let disk = Disk::open_checked(path, leaves, C::SCHEMA, |raw, row| {
            let key = codec.decode_key(raw)?;
            if codec.encode_key(&key)? != raw {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "noncanonical stored key",
                ));
            }
            if let Some(payload) = &row.value {
                drop(codec.decode_value(payload)?);
            }
            Ok(())
        })?;
        Ok(Self::attach(disk, codec, clock))
    }

    fn attach(disk: Disk, codec: C, clock: T) -> Self {
        Self {
            disk,
            codec,
            clock,
            cache: BTreeMap::new(),
            poisoned: false,
            key_type: PhantomData,
        }
    }

    fn healthy(&self) -> io::Result<()> {
        if self.poisoned {
            return Err(io::Error::other(
                "uncertain commit or invalid stored record; reopen required",
            ));
        }
        Ok(())
    }

    fn wire_key(&self, key: &K) -> io::Result<Vec<u8>> {
        let bytes = self.codec.encode_key(key)?;
        let decoded = self.codec.decode_key(&bytes)?;
        if decoded != *key || self.codec.encode_key(&decoded)? != bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "key codec fails canonical round trip",
            ));
        }
        Ok(bytes)
    }

    fn load(&mut self, raw: &[u8]) -> io::Result<()> {
        if self.cache.contains_key(raw) {
            return Ok(());
        }
        // A codec panic or invalid stored record must not expose a partly loaded view.
        self.poisoned = true;
        if let Some(record) = self.disk.get(raw)? {
            if let Some(bytes) = record.value {
                let expiry = match record.expiry {
                    Some((secs, nanos)) if nanos < 1_000_000_000 => {
                        Some(Duration::new(secs, nanos))
                    }
                    Some(_) => {
                        return Err(io::Error::new(
                            io::ErrorKind::InvalidData,
                            "invalid stored TTL",
                        ));
                    }
                    None => None,
                };
                self.cache.insert(
                    raw.to_vec(),
                    Cell {
                        value: self.codec.decode_value(&bytes)?,
                        expiry,
                    },
                );
            } else if record.expiry.is_some() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "tombstone carries TTL",
                ));
            }
        }
        self.poisoned = false;
        Ok(())
    }

    /// Borrows the resident native object. Rust prevents mutation until the borrow ends.
    pub fn get(&mut self, key: &K) -> io::Result<Option<&V>> {
        self.healthy()?;
        let raw = self.wire_key(key)?;
        self.load(&raw)?;
        Ok(self
            .cache
            .get(&raw)
            .filter(|item| item.expiry.is_none() || item.visible(self.clock.now()))
            .map(|item| &item.value))
    }

    /// Read the declared keys in caller order, then atomically apply their changes.
    /// Keep-only transactions do no persistent work. Preflight errors/panics precede
    /// publication. A disk error after entering commit makes the handle unusable.
    pub fn transaction<const N: usize, R>(
        &mut self,
        keys: [K; N],
        f: impl FnOnce([Option<View<'_, V>>; N]) -> io::Result<([Change<V>; N], R)>,
    ) -> io::Result<R> {
        self.healthy()?;
        let encoded: Vec<_> = keys
            .iter()
            .map(|key| self.wire_key(key))
            .collect::<io::Result<_>>()?;
        for i in 0..N {
            if (0..i).any(|j| keys[i] == keys[j] || encoded[i] == encoded[j]) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "duplicate transaction key",
                ));
            }
            self.load(&encoded[i])?;
        }
        let observed = self.clock.now();
        let views = std::array::from_fn(|i| {
            self.cache
                .get(&encoded[i])
                .filter(|item| item.visible(observed))
                .map(|item| View {
                    value: &item.value,
                    expires_at: item.expiry,
                })
        });
        let (changes, result) = f(views)?;
        if changes.iter().all(|change| matches!(change, Change::Keep)) {
            return Ok(result);
        }

        let prepared = self.clock.now();
        let mut wire = BTreeMap::new();
        let mut staged = Vec::new();
        for (key, change) in encoded.into_iter().zip(changes) {
            let cell = match change {
                Change::Keep => continue,
                Change::Put(value, expiry) if expiry.is_none_or(|deadline| prepared < deadline) => {
                    Some(Cell { value, expiry })
                }
                _ => None,
            };
            let payload = cell
                .as_ref()
                .map(|item| self.codec.encode_value(&item.value))
                .transpose()?;
            let deadline = cell
                .as_ref()
                .and_then(|item| item.expiry)
                .map(|d| (d.as_secs(), d.subsec_nanos()));
            wire.insert(key.clone(), (payload, deadline));
            staged.push((key, cell));
        }
        let mut retired = Vec::with_capacity(staged.len());
        self.poisoned = true;
        self.disk.commit(wire)?;
        for (key, cell) in staged {
            let old = match cell {
                Some(new) => self.cache.insert(key, new),
                None => self.cache.remove(&key),
            };
            retired.push(old);
        }
        self.poisoned = false;
        // A destructor may panic. All new entries are already published in both layers.
        drop(retired);
        Ok(result)
    }

    /// Transfer the exact resident V after the durable delete. No V: Clone bound.
    pub fn take(&mut self, key: &K) -> io::Result<Option<V>> {
        self.healthy()?;
        let raw = self.wire_key(key)?;
        self.load(&raw)?;
        let live = self
            .cache
            .get(&raw)
            .is_some_and(|item| item.expiry.is_none() || item.visible(self.clock.now()));
        let changes = BTreeMap::from([(raw.clone(), (None, None))]);
        self.poisoned = true;
        self.disk.commit(changes)?;
        let old = self.cache.remove(&raw);
        self.poisoned = false;
        Ok(old.filter(|_| live).map(|item| item.value))
    }
}
