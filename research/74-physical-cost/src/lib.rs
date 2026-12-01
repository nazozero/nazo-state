#![forbid(unsafe_code)]

#[allow(dead_code)]
#[path = "../../../src/store.rs"]
mod store;
pub use store::{Change, EntryRef, SweepStats};

use serde::{Serialize, de::DeserializeOwned};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::{Mutex, atomic::{AtomicBool, Ordering}};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use store::Store;

const BLOCK: usize = 4096;
const MAGIC: &[u8; 8] = b"NZSHDW01";
const RECORD_HEADER: usize = 16;
const ROOT_SELECTORS: usize = 56;
const ROOT_HASH: usize = BLOCK - 32;

type Digest = [u8; 32];
type Staged = (usize, Option<Vec<u8>>);
type Loaded<V> = Vec<(u64, Option<Instant>, V)>;

#[derive(Debug, Clone, Copy)]
pub struct Config {
    /// Stable application IDs are the integers in 0..slots.
    pub slots: usize,
    /// Maximum accepted Postcard-encoded value length.
    pub max_encoded_value: usize,
    pub shards: usize,
}

impl Config {
    fn check(self) -> io::Result<()> {
        if self.slots == 0 || self.slots > ROOT_HASH - ROOT_SELECTORS ||
            self.max_encoded_value == 0 || self.max_encoded_value > 64 * 1024 ||
            !self.shards.is_power_of_two() || self.shards > 65536 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid shadow geometry"));
        }
        Ok(())
    }

    fn stride(self) -> u64 {
        (self.max_encoded_value + RECORD_HEADER).next_multiple_of(BLOCK) as u64
    }

    fn len(self) -> u64 {
        2 * BLOCK as u64 + self.slots as u64 * 3 * self.stride()
    }

    fn offset(self, key: usize, variant: u8) -> u64 {
        2 * BLOCK as u64 + (key as u64 * 3 + u64::from(variant - 1)) * self.stride()
    }
}

fn invalid(s: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, s)
}

fn digest(bytes: &[u8]) -> Digest {
    *blake3::hash(bytes).as_bytes()
}

fn leaf(key: usize, record: &[u8]) -> Digest {
    let mut h = blake3::Hasher::new();
    h.update(b"nazo-rooted-record-v1");
    h.update(&(key as u64).to_le_bytes());
    h.update(record);
    *h.finalize().as_bytes()
}

fn parent(a: Digest, b: Digest) -> Digest {
    let mut h = blake3::Hasher::new();
    h.update(b"nazo-rooted-parent-v1");
    h.update(&a);
    h.update(&b);
    *h.finalize().as_bytes()
}

struct Merkle {
    nodes: Vec<Digest>,
    leaves: usize,
}

impl Merkle {
    fn blank_leaf() -> Digest {
        digest(b"nazo-rooted-empty-v1")
    }

    fn new(slots: usize) -> Self {
        let leaves = slots.next_power_of_two();
        let mut nodes = vec![Self::blank_leaf(); 2 * leaves];
        for i in (1..leaves).rev() {
            nodes[i] = parent(nodes[2 * i], nodes[2 * i + 1]);
        }
        Self { nodes, leaves }
    }

    fn set(&mut self, key: usize, value: Digest) {
        let mut i = self.leaves + key;
        self.nodes[i] = value;
        while i > 1 {
            i /= 2;
            self.nodes[i] = parent(self.nodes[2 * i], self.nodes[2 * i + 1]);
        }
    }

    fn root(&self) -> Digest {
        self.nodes[1]
    }
}

#[derive(Clone)]
struct Root {
    epoch: u64,
    digest: Digest,
    selectors: Vec<u8>,
}

impl Root {
    fn encode(&self, config: Config) -> [u8; BLOCK] {
        let mut b = [0; BLOCK];
        b[..8].copy_from_slice(MAGIC);
        b[8..16].copy_from_slice(&self.epoch.to_le_bytes());
        b[16..20].copy_from_slice(&(config.slots as u32).to_le_bytes());
        b[20..24].copy_from_slice(&(config.max_encoded_value as u32).to_le_bytes());
        b[24..56].copy_from_slice(&self.digest);
        b[ROOT_SELECTORS..ROOT_SELECTORS + config.slots].copy_from_slice(&self.selectors);
        let hash = digest(&b[..ROOT_HASH]);
        b[ROOT_HASH..].copy_from_slice(&hash);
        b
    }

    fn decode(b: &[u8; BLOCK], config: Config) -> Option<Self> {
        if &b[..8] != MAGIC || digest(&b[..ROOT_HASH]) != b[ROOT_HASH..] ||
            u32::from_le_bytes(b[16..20].try_into().unwrap()) as usize != config.slots ||
            u32::from_le_bytes(b[20..24].try_into().unwrap()) as usize != config.max_encoded_value {
            return None;
        }
        let selectors = b[ROOT_SELECTORS..ROOT_SELECTORS + config.slots].to_vec();
        let epoch = u64::from_le_bytes(b[8..16].try_into().unwrap());
        if epoch == 0 || selectors.iter().any(|&x| x > 3) {
            return None;
        }
        Some(Self { epoch, digest: b[24..56].try_into().unwrap(), selectors })
    }
}

fn record<V: Serialize>(value: &V, expires_at: Option<Instant>, cfg: Config) -> io::Result<Vec<u8>> {
    let deadline = match expires_at {
        None => 0,
        Some(expires) => {
            let now = Instant::now();
            let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
            let when = unix.checked_add(expires.saturating_duration_since(now))
                .ok_or_else(|| invalid("expiration overflow"))?;
            u64::try_from(when.as_nanos()).map_err(io::Error::other)?
        }
    };
    let mut header = vec![0; RECORD_HEADER];
    header[..8].copy_from_slice(&deadline.to_le_bytes());
    let mut b = postcard::to_extend(value, header).map_err(io::Error::other)?;
    let payload = b.len() - RECORD_HEADER;
    if payload > cfg.max_encoded_value {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "encoded value exceeds fixed slot capacity"));
    }
    b[8..12].copy_from_slice(&(payload as u32).to_le_bytes());
    b[12..16].copy_from_slice(b"REC1");
    Ok(b)
}

struct Disk {
    file: File,
    config: Config,
    roots: [Option<Root>; 2],
    active: usize,
    tree: Merkle,
}

impl Disk {
    fn open<V: DeserializeOwned>(path: &Path, config: Config) -> io::Result<(Self, Loaded<V>)> {
        let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
        std::fs::create_dir_all(parent)?;
        let parent = std::fs::canonicalize(parent)?;
        // A crash can leave a directory intact in page cache without making its
        // name durable. Repair every ancestor edge on both creation and retry.
        for ancestor in parent.ancestors().skip(1) {
            File::open(ancestor)?.sync_all()?;
        }
        let file = OpenOptions::new().create(true).truncate(false).read(true).write(true).open(path)?;
        file.try_lock().map_err(io::Error::other)?;
        let root_bytes = || [0; BLOCK];
        if file.metadata()?.len() == 0 {
            // Lazy file allocation is charged to early writes. No preallocation hides
            // first-touch cost. Each slot and both anchors start on a separate page.
            file.set_len(config.len())?;
            let empty = Root {epoch: 1, digest: Merkle::new(config.slots).root(), selectors: vec![0; config.slots]};
            file.write_all_at(&empty.encode(config), 0)?;
            file.sync_all()?;
        }
        if file.metadata()?.len() != config.len() {
            return Err(invalid("unexpected shadow file length"));
        }
        let mut roots = [None, None];
        for (i, root) in roots.iter_mut().enumerate() {
            let mut buf = root_bytes();
            file.read_exact_at(&mut buf, (i * BLOCK) as u64)?;
            *root = Root::decode(&buf, config);
        }
        let mut order = [0, 1];
        order.sort_unstable_by_key(|&i| std::cmp::Reverse(roots[i].as_ref().map(|r| r.epoch)));
        let now = Instant::now();
        let wall = SystemTime::now().duration_since(UNIX_EPOCH).map_err(io::Error::other)?;
        for active in order {
            let Some(root) = &roots[active] else { continue; };
            let Some((tree, records)) = Self::load(&file, root, config, now, wall)? else { continue; };
            // A process crash can leave an unacknowledged but complete root in
            // page cache. Promote it to stable storage before slot reuse.
            file.sync_data()?;
            File::open(&parent)?.sync_all()?;
            return Ok((Self { file, config, roots, active, tree }, records));
        }
        Err(invalid("no intact anchor and referenced state"))
    }

    fn load<V: DeserializeOwned>(
        file: &File, root: &Root, cfg: Config, now: Instant, wall: Duration,
    ) -> io::Result<Option<(Merkle, Loaded<V>)>> {
        let mut tree = Merkle::new(cfg.slots);
        let mut verified_records = Vec::new();
        for (key, &slot) in root.selectors.iter().enumerate() {
            if slot == 0 { continue; }
            let mut raw = vec![0; RECORD_HEADER];
            let offset = cfg.offset(key, slot);
            file.read_exact_at(&mut raw, offset)?;
            let len = u32::from_le_bytes(raw[8..12].try_into().unwrap()) as usize;
            if &raw[12..16] != b"REC1" || len > cfg.max_encoded_value { return Ok(None); }
            raw.resize(RECORD_HEADER + len, 0);
            file.read_exact_at(&mut raw[RECORD_HEADER..], offset + RECORD_HEADER as u64)?;
            tree.nodes[tree.leaves + key] = leaf(key, &raw);
            verified_records.push((key as u64, raw));
        }
        for i in (1..tree.leaves).rev() {
            tree.nodes[i] = parent(tree.nodes[2 * i], tree.nodes[2 * i + 1]);
        }
        if tree.root() != root.digest {
            return Ok(None);
        }
        // Do not run application deserializers on state which is not certified by the anchor.
        let mut cells = Vec::new();
        for (key, raw) in verified_records {
            let deadline = u64::from_le_bytes(raw[..8].try_into().unwrap());
            let expires = if deadline == 0 {
                None
            } else {
                let Some(remaining) = Duration::from_nanos(deadline).checked_sub(wall) else { continue; };
                if remaining.is_zero() { continue; }
                let t = now.checked_add(remaining).ok_or_else(|| invalid("verified deadline exceeds clock range"))?;
                Some(t)
            };
            let (value, rest) = postcard::take_from_bytes(&raw[RECORD_HEADER..]).map_err(io::Error::other)?;
            if !rest.is_empty() { return Err(invalid("verified record has trailing bytes")); }
            cells.push((key, expires, value));
        }
        Ok(Some((tree, cells)))
    }

    fn commit(&mut self, records: Vec<Staged>) -> io::Result<()> {
        let old = self.roots[self.active].as_ref().unwrap();
        if records.iter().all(|(key,v)| v.is_none() && old.selectors[*key] == 0) {
            return Ok(());
        }
        let target = 1 - self.active;
        let other = self.roots[target].as_ref();
        let mut next = old.clone();
        next.epoch = next.epoch.checked_add(1).ok_or_else(|| invalid("shadow epoch exhausted"))?;
        for (key, bytes) in records {
            match bytes {
                Some(bytes) => {
                    let occupied = old.selectors[key];
                    let reserve = other.map_or(0, |r| r.selectors[key]);
                    let variant = (1..=3).find(|&i| i != occupied && i != reserve).unwrap();
                    self.file.write_all_at(&bytes, self.config.offset(key, variant))?;
                    next.selectors[key] = variant;
                    self.tree.set(key, leaf(key, &bytes));
                }
                None => {
                    next.selectors[key] = 0;
                    self.tree.set(key, Merkle::blank_leaf());
                }
            }
        }
        next.digest = self.tree.root();
        self.file.write_all_at(&next.encode(self.config), (target * BLOCK) as u64)?;
        self.file.sync_data()?;
        self.roots[target] = Some(next);
        self.active = target;
        Ok(())
    }
}

/// Research-only stable-slot store. Values remain ordinary native Rust values.
/// The bounded u64 key domain and encoded value ceiling are explicit format limits.
pub struct ShadowStore<V> {
    inner: Store<u64, V>,
    disk: Mutex<Disk>,
    failed: AtomicBool,
    config: Config,
}

impl<V: Serialize + DeserializeOwned> ShadowStore<V> {
    pub fn open(path: impl AsRef<Path>, config: Config) -> io::Result<Self> {
        config.check()?;
        let (disk, cells) = Disk::open(path.as_ref(), config)?;
        let inner = Store::with_shards(0, config.shards);
        for (key, deadline, value) in cells {
            match deadline {
                Some(t) => { inner.insert_until(key, value, t); }
                None => { inner.insert(key, value); }
            }
        }
        Ok(Self { inner, disk: Mutex::new(disk), failed: AtomicBool::new(false), config })
    }

    fn healthy(&self) -> io::Result<()> {
        if self.failed.load(Ordering::Acquire) {
            return Err(io::Error::other("previous persistence failure; close and reopen"));
        }
        Ok(())
    }

    fn slot(&self, key: u64) -> io::Result<usize> {
        usize::try_from(key).ok().filter(|&i| i < self.config.slots)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "key outside fixed slot domain"))
    }

    fn apply(&self, records: Vec<Staged>) -> io::Result<()> {
        self.healthy()?;
        if records.is_empty() { return Ok(()); }
        let mut disk = self.disk.lock().map_err(|_| io::Error::other("shadow disk mutex poisoned"))?;
        self.healthy()?;
        if let Err(e) = disk.commit(records) {
            self.failed.store(true, Ordering::Release);
            return Err(e);
        }
        Ok(())
    }

    fn encode(&self, slot: usize, change: &Change<V>) -> io::Result<Option<Staged>> {
        Ok(match change {
            Change::Keep => None,
            Change::Delete => Some((slot, None)),
            Change::Put { value, expires_at } => {
                let payload = if expires_at.is_some_and(|t| t <= Instant::now()) {
                    None
                } else {
                    Some(record(value, *expires_at, self.config)?)
                };
                Some((slot, payload))
            }
        })
    }

    pub fn read<R>(&self, key: &u64, read: impl FnOnce(Option<&V>) -> R) -> io::Result<R> {
        self.slot(*key)?;
        self.inner.read(key, |v| {
            self.healthy()?;
            Ok(read(v))
        })
    }

    pub fn prepare_read<'a>(&'a self, key: &'a u64) -> io::Result<ShadowPreparedRead<'a, V>> {
        self.slot(*key)?;
        self.healthy()?;
        Ok(ShadowPreparedRead { prepared: self.inner.prepare_read(key), store: self })
    }

    pub fn checkpoint(&self) -> io::Result<()> {
        self.healthy()?;
        let _disk = self.disk.lock().map_err(|_| io::Error::other("shadow disk mutex poisoned"))?;
        self.healthy()
    }

    pub fn resident_len(&self) -> io::Result<usize> {
        self.healthy()?;
        Ok(self.inner.resident_len())
    }

    pub fn shrink_to_fit(&self) -> io::Result<()> {
        self.healthy()?;
        self.inner.shrink_to_fit();
        self.healthy()
    }

    fn change<R>(&self, key: u64, update: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R))
        -> io::Result<(R, Option<V>)> {
        let slot = self.slot(key)?;
        self.healthy()?;
        let ((result, rejected), old) = self.inner.mutate(key, |entry| {
            let (change, result) = update(entry);
            let applied = self.encode(slot, &change).and_then(|r| self.apply(r.into_iter().collect()));
            match applied {
                Ok(()) => (change, (Ok(result), None)),
                Err(e) => (Change::Keep, (Err(e), Some((change, result)))),
            }
        }, |_,_| Ok::<(),std::convert::Infallible>(())).unwrap();
        drop(rejected);
        let answer = result?;
        self.healthy()?;
        Ok((answer, old))
    }

    pub fn insert(&self, key: u64, value: V) -> io::Result<Option<V>> {
        self.change(key, |_| (Change::set(value), ())).map(|(_, old)| old)
    }

    pub fn insert_until(&self, key: u64, value: V, time: Instant) -> io::Result<Option<V>> {
        self.change(key, |_| (Change::until(value, time), ())).map(|(_, old)| old)
    }

    pub fn insert_if_absent(&self, key: u64, value: V, deadline: Option<Instant>) -> io::Result<bool> {
        self.update(key, |old| if old.is_some() {
            (Change::Keep, Some(value))
        } else {
            (Change::Put { value, expires_at: deadline }, None)
        }).map(|unused| unused.is_none())
    }

    pub fn remove(&self, key: u64) -> io::Result<Option<V>> {
        self.change(key, |_| (Change::Delete, ())).map(|(_, old)| old)
    }

    pub fn update<R>(&self, key: u64, f: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R)) -> io::Result<R> {
        self.change(key, f).map(|(r, _)| r)
    }

    pub fn transaction<const N: usize, R>(&self, keys: [u64; N],
        update: impl FnOnce([Option<EntryRef<'_, V>>; N]) -> ([Change<V>; N], R)) -> io::Result<R> {
        self.healthy()?;
        for key in keys { self.slot(key)?; }
        let (answer, rejected) = self.inner.transaction(keys, |entries| {
            let (changes, result) = update(entries);
            let mut staged = Vec::new();
            let prepared = keys.iter().copied().zip(changes.iter()).try_for_each(|(k,c)| {
                if let Some(item) = self.encode(k as usize, c)? { staged.push(item); }
                Ok::<_,io::Error>(())
            });
            match prepared.and_then(|_| self.apply(staged)) {
                Ok(()) => (changes, (Ok(result), None)),
                Err(e) => (std::array::from_fn(|_| Change::Keep), (Err(e), Some((changes, result)))),
            }
        }).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "duplicate transaction key"))?;
        drop(rejected);
        let answer = answer?;
        self.healthy()?;
        Ok(answer)
    }

    pub fn set_expiration(&self, key: &u64, deadline: Option<Instant>) -> io::Result<bool> {
        let slot = self.slot(*key)?;
        self.healthy()?;
        let changed = self.inner.change_expiration(key, deadline, |_, value, expires_at| {
            let bytes = if expires_at.is_some_and(|t| t <= Instant::now()) {
                None
            } else {
                Some(record(value, expires_at, self.config)?)
            };
            self.apply(vec![(slot,bytes)])
        })?;
        self.healthy()?;
        Ok(changed)
    }

    pub fn sweep(&self, shard_budget: usize) -> io::Result<SweepStats> {
        self.healthy()?;
        Ok(self.inner.sweep(shard_budget))
    }
}

pub struct ShadowPreparedRead<'a, V> {
    prepared: store::PreparedRead<'a, u64, V, u64>,
    store: &'a ShadowStore<V>,
}

impl<V: Serialize + DeserializeOwned> ShadowPreparedRead<'_, V> {
    pub fn read<R>(&self, read: impl FnOnce(Option<&V>) -> R) -> io::Result<R> {
        self.prepared.read(|v| {
            self.store.healthy()?;
            Ok(read(v))
        })
    }
}

#[cfg(test)]
mod tests;

