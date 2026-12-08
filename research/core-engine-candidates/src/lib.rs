//! One byte keyspace with atomic callbacks and consistent versioned reads.
//! Deadlines are nanoseconds on a fixed wall/monotonic correspondence. Zero is permanent.
//! Callbacks run once under their declared locks and must not re-enter the live engine.
#![forbid(unsafe_code)]

mod disk;
mod fixed;
#[cfg(feature = "flat-cells")]
mod flat;
#[cfg(all(feature = "hash-pages", not(feature = "flat-cells")))]
mod hash_pages;
mod index;
#[cfg(feature = "hash-pages")]
mod record;
#[cfg(feature = "group-sync")]
mod sync_group;
use ahash::RandomState;
#[cfg(feature = "flat-cells")]
use flat::Index;
#[cfg(all(feature = "hash-pages", not(feature = "flat-cells")))]
use hash_pages::Index;
#[cfg(not(feature = "hash-pages"))]
use index::Index;
use index::Row;
pub use index::Value;
use parking_lot::{Mutex, RwLock};
use smallvec::SmallVec;
use std::{
    hash::{BuildHasher, Hasher},
    io,
    path::Path,
    sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Copy, Clone)]
pub enum Mode {
    Write,
    Sync,
}
#[derive(Debug, Copy, Clone)]
pub struct Entry<'a> {
    pub value: &'a [u8],
    pub deadline: u64,
}

#[derive(Debug)]
pub enum Edit {
    Keep,
    Put(Vec<u8>, u64),
    Delete,
    Deadline(u64),
    Patch { offset: usize, bytes: Vec<u8> },
}

impl Row {
    fn view(&self) -> Entry<'_> {
        Entry {
            value: self.value.bytes(),
            deadline: self.deadline,
        }
    }
}

#[cfg(not(feature = "hash-pages"))]
impl Index {
    fn peek(&self, key: &[u8], h: u64) -> Option<Entry<'_>> {
        self.get(key, h).map(Row::view)
    }
    fn scan(&self, mut f: impl FnMut(&[u8], Entry<'_>)) {
        self.visit(|k, r| f(k, r.view()));
    }
}

fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}
fn live(row: Option<Entry<'_>>, now: impl FnOnce() -> u64) -> Option<Entry<'_>> {
    row.filter(|r| r.deadline == 0 || r.deadline > now())
}
fn hash(state: &RandomState, key: &[u8]) -> u64 {
    let mut h = state.build_hasher();
    h.write(key);
    h.finish()
}
fn shard(hash: u64, n: usize) -> usize {
    ((hash >> 32) as usize) & (n - 1)
}

struct Journal {
    #[cfg(feature = "group-sync")]
    group: Option<sync_group::Group>,
    disk: Mutex<disk::Disk>,
    failed: AtomicBool,
    checkpoint: Mutex<()>,
}
pub struct Engine {
    shards: Box<[RwLock<Index>]>,
    hash: RandomState,
    mono: Instant,
    unix: u64,
    journal: Option<Journal>,
    cursor: AtomicUsize,
}
impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

fn default_shards() -> usize {
    if std::thread::available_parallelism().is_ok_and(|n| n.get() == 1) {
        8
    } else {
        256
    }
}

impl Engine {
    pub fn new() -> Self {
        Self::with_shards(default_shards())
    }
    pub fn with_shards(count: usize) -> Self {
        assert!(count.is_power_of_two() && count <= 65536);
        let hash = RandomState::new();
        #[cfg(feature = "flat-cells")]
        let new_index = || Index::new(&hash);
        #[cfg(not(feature = "flat-cells"))]
        let new_index = Index::default;
        Self {
            shards: (0..count).map(|_| RwLock::new(new_index())).collect(),
            hash,
            mono: Instant::now(),
            unix: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
                .min(u64::MAX as u128) as u64,
            journal: None,
            cursor: AtomicUsize::new(0),
        }
    }
    pub fn open(path: impl AsRef<Path>, mode: Mode) -> io::Result<Self> {
        Self::open_with_shards(path, mode, default_shards())
    }
    pub fn open_with_shards(path: impl AsRef<Path>, mode: Mode, count: usize) -> io::Result<Self> {
        use disk::Change;
        let mut db = Self::with_shards(count);
        let disk = disk::Disk::open(path.as_ref(), matches!(mode, Mode::Sync), |change| {
            let key = match &change {
                Change::Put(k, ..)
                | Change::Delete(k)
                | Change::Deadline(k, _)
                | Change::Patch(k, ..) => *k,
            };
            let (id, h) = db.route(key);
            let table = db.shards[id].get_mut();
            let applied = match change {
                Change::Put(_, v, deadline) => {
                    #[cfg(feature = "extent-cells")]
                    table.put_input(key, h, record::Input::Borrowed(v), deadline);
                    #[cfg(not(feature = "extent-cells"))]
                    table.put(
                        key,
                        h,
                        Row {
                            value: Value::from_slice(v),
                            deadline,
                        },
                    );
                    true
                }
                Change::Delete(_) => {
                    table.remove(key, h);
                    true
                }
                Change::Deadline(_, d) => table.set_deadline(key, h, d),
                Change::Patch(_, offset, v) => table.patch(key, h, offset, v),
            };
            if applied {
                Ok(())
            } else {
                Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid replay delta",
                ))
            }
        })?;
        // A later PERSIST can revive the physical operand relative to recovery time.
        // Apply all deltas before filtering by the clock of the new instance.
        let now = db.now();
        for shard in &mut db.shards {
            shard.get_mut().expire(now, usize::MAX);
        }
        db.journal = Some(Journal {
            #[cfg(feature = "group-sync")]
            group: matches!(mode, Mode::Sync).then(sync_group::Group::default),
            disk: Mutex::new(disk),
            failed: AtomicBool::new(false),
            checkpoint: Mutex::new(()),
        });
        Ok(db)
    }
    pub fn now(&self) -> u64 {
        self.unix
            .saturating_add(self.mono.elapsed().as_nanos().min(u64::MAX as u128) as u64)
    }
    pub fn deadline_after(&self, after: Duration) -> io::Result<u64> {
        let n = u64::try_from(after.as_nanos()).map_err(|_| invalid("deadline out of range"))?;
        self.now()
            .checked_add(n)
            .ok_or_else(|| invalid("deadline out of range"))
    }
    fn route(&self, key: &[u8]) -> (usize, u64) {
        let h = hash(&self.hash, key);
        (shard(h, self.shards.len()), h)
    }
    fn healthy(&self) -> io::Result<()> {
        if self
            .journal
            .as_ref()
            .is_some_and(|j| j.failed.load(Ordering::Acquire))
        {
            Err(io::Error::other("uncertain journal state; reopen required"))
        } else {
            Ok(())
        }
    }
    fn append(&self, changes: &[disk::Change<'_>]) -> io::Result<()> {
        if let Some(j) = &self.journal {
            #[cfg(feature = "group-sync")]
            if let Some(group) = &j.group {
                return group.append(j, changes);
            }
            let mut d = j.disk.lock();
            self.healthy()?;
            let result = d.append(changes);
            if !d.healthy() {
                j.failed.store(true, Ordering::Release);
            }
            result?;
        }
        Ok(())
    }
    pub fn durability_barrier(&self) -> io::Result<()> {
        if let Some(j) = &self.journal {
            let mut d = j.disk.lock();
            self.healthy()?;
            d.sync()
                .inspect_err(|_| j.failed.store(true, Ordering::Release))?;
        }
        Ok(())
    }
    pub fn read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> io::Result<R> {
        let (id, h) = self.route(key);
        let g = self.shards[id].read();
        self.healthy()?;
        Ok(f(live(g.peek(key, h), || self.now()).map(|r| r.value)))
    }
    pub fn put_bytes(&self, key: &[u8], v: &[u8], deadline: u64) -> io::Result<()> {
        #[cfg(feature = "extent-cells")]
        return self.publish_input(key, record::Input::Borrowed(v), deadline);
        #[cfg(not(feature = "extent-cells"))]
        self.put_value(key, Value::from_slice(v), deadline)
    }
    pub fn put(&self, key: &[u8], v: Vec<u8>, deadline: u64) -> io::Result<()> {
        #[cfg(feature = "extent-cells")]
        return self.publish_input(key, record::Input::Owned(v), deadline);
        #[cfg(not(feature = "extent-cells"))]
        self.put_value(key, Value::from_vec(v), deadline)
    }
    #[cfg(feature = "extent-cells")]
    fn publish_input(&self, key: &[u8], input: record::Input<'_>, deadline: u64) -> io::Result<()> {
        // Prepare independently owned large values outside the shard lock.
        let input = input.prepare(key);
        let (id, h) = self.route(key);
        let mut g = self.shards[id].write();
        if self.journal.is_some() {
            self.append(&[disk::Change::Put(key, input.bytes(), deadline)])?;
        }
        let retired = g.put_input(key, h, input, deadline);
        drop(g);
        drop(retired);
        Ok(())
    }
    #[cfg(not(feature = "extent-cells"))]
    fn put_value(&self, key: &[u8], value: Value, deadline: u64) -> io::Result<()> {
        let (id, h) = self.route(key);
        let mut g = self.shards[id].write();
        if self.journal.is_some() {
            self.append(&[disk::Change::Put(key, value.bytes(), deadline)])?;
        }
        let retired = g.put(key, h, Row { value, deadline });
        drop(g);
        drop(retired);
        Ok(())
    }
    pub fn remove(&self, key: &[u8]) -> io::Result<Option<Value>> {
        let (id, h) = self.route(key);
        let mut g = self.shards[id].write();
        self.healthy()?;
        let admission = if self.journal.is_some() {
            let row = g.peek(key, h);
            let existed = live(row, || self.now()).is_some();
            if row.is_some() {
                self.append(&[disk::Change::Delete(key)])?;
            }
            Some(existed)
        } else {
            None
        };
        let old = g.remove(key, h);
        let existed =
            admission.unwrap_or_else(|| live(old.as_ref().map(Row::view), || self.now()).is_some());
        drop(g);
        Ok(old.filter(|_| existed).map(|r| r.value))
    }
    pub fn insert_if_absent(&self, key: &[u8], v: Vec<u8>, deadline: u64) -> io::Result<bool> {
        let (id, h) = self.route(key);
        let mut g = self.shards[id].write();
        self.healthy()?;
        if live(g.peek(key, h), || self.now()).is_some() {
            return Ok(false);
        }
        #[cfg(feature = "extent-cells")]
        let value = record::Input::Owned(v);
        #[cfg(not(feature = "extent-cells"))]
        let value = Value::from_vec(v);
        if self.journal.is_some() {
            self.append(&[disk::Change::Put(key, value.bytes(), deadline)])?;
        }
        #[cfg(feature = "extent-cells")]
        let retired = g.put_input(key, h, value, deadline);
        #[cfg(not(feature = "extent-cells"))]
        let retired = g.put(key, h, Row { value, deadline });
        drop(g);
        drop(retired);
        Ok(true)
    }
    pub fn update<R>(
        &self,
        key: &[u8],
        f: impl FnOnce(Option<Entry<'_>>) -> io::Result<(Edit, R)>,
    ) -> io::Result<R> {
        let (id, h) = self.route(key);
        // If validation or WAL append fails, drop an arbitrary callback result after unlocking.
        let pending;
        let mut g = self.shards[id].write();
        self.healthy()?;
        let raw = g.peek(key, h);
        let seen = live(raw, || self.now());
        pending = f(seen)?;
        let Some(op) = log_change(key, &pending.0, raw.is_some(), seen)? else {
            drop(g);
            return Ok(pending.1);
        };
        if self.journal.is_some() {
            self.append(&[op])?;
        }
        let (edit, result) = pending;
        let retired = apply(&mut g, key, h, edit);
        drop(g);
        drop(retired);
        Ok(result)
    }
    pub fn transaction<R>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<Entry<'_>>]) -> io::Result<(Vec<Edit>, R)>,
    ) -> io::Result<R> {
        let plan = Plan::new(self, keys, true)?;
        let pending;
        let mut guards: SmallVec<[_; 4]> =
            plan.ids.iter().map(|&i| self.shards[i].write()).collect();
        self.healthy()?;
        let mut clock = None;
        let raw: SmallVec<[_; 4]> = plan
            .routes
            .iter()
            .zip(keys)
            .map(|(&(pos, h), &key)| guards[pos].peek(key, h))
            .collect();
        let observed: SmallVec<[_; 4]> = raw
            .iter()
            .map(|&row| live(row, || *clock.get_or_insert_with(|| self.now())))
            .collect();
        pending = f(&observed)?;
        let edits = &pending.0;
        if edits.len() != keys.len() {
            return Err(invalid("wrong edit count"));
        }
        let mut active = SmallVec::<[bool; 4]>::new();
        {
            let mut records = SmallVec::<[disk::Change<'_>; 4]>::new();
            for i in 0..keys.len() {
                let change = log_change(keys[i], &edits[i], raw[i].is_some(), observed[i])?;
                active.push(change.is_some());
                if self.journal.is_some()
                    && let Some(change) = change
                {
                    records.push(change);
                }
            }
            if !records.is_empty() {
                self.append(&records)?;
            }
        }
        drop(raw);
        drop(observed);
        let (edits, result) = pending;
        let mut retired = SmallVec::<[Row; 4]>::new();
        for (i, edit) in edits.into_iter().enumerate() {
            if active[i] {
                let (pos, h) = plan.routes[i];
                if let Some(old) = apply(&mut guards[pos], keys[i], h, edit) {
                    retired.push(old);
                }
            }
        }
        drop(guards);
        drop(retired);
        Ok(result)
    }
    pub fn read_many<R>(
        &self,
        keys: &[&[u8]],
        f: impl FnOnce(&[Option<Entry<'_>>]) -> R,
    ) -> io::Result<R> {
        let plan = Plan::new(self, keys, false)?;
        let guards: SmallVec<[_; 4]> = plan.ids.iter().map(|&i| self.shards[i].read()).collect();
        self.healthy()?;
        let mut clock = None;
        let seen: SmallVec<[_; 4]> = plan
            .routes
            .iter()
            .zip(keys)
            .map(|(&(pos, h), &k)| {
                live(guards[pos].peek(k, h), || {
                    *clock.get_or_insert_with(|| self.now())
                })
            })
            .collect();
        Ok(f(&seen))
    }
    pub fn replace_many(&self, mut entries: Vec<(Vec<u8>, Vec<u8>)>) -> io::Result<()> {
        if entries.len() > 64 {
            return Err(invalid("batch exceeds 64 positions"));
        }
        entries.reverse();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries.dedup_by(|a, b| a.0 == b.0);
        let (keys, values): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        let keys: SmallVec<[_; 4]> = keys.iter().map(Vec::as_slice).collect();
        self.transaction(&keys, |_| {
            Ok((values.into_iter().map(|v| Edit::Put(v, 0)).collect(), ()))
        })
    }
    pub fn remove_many(&self, mut keys: Vec<Vec<u8>>) -> io::Result<usize> {
        if keys.len() > 64 {
            return Err(invalid("batch exceeds 64 positions"));
        }
        keys.sort_unstable();
        keys.dedup();
        let keys: SmallVec<[_; 4]> = keys.iter().map(Vec::as_slice).collect();
        self.transaction(&keys, |seen| {
            Ok((
                seen.iter().map(|_| Edit::Delete).collect(),
                seen.iter().flatten().count(),
            ))
        })
    }
    pub fn sweep(&self, shards: usize, limit: usize) -> io::Result<usize> {
        self.healthy()?;
        if limit == 0 {
            return Ok(0);
        }
        let now = self.now();
        let mut n = 0;
        for _ in 0..shards.min(self.shards.len()) {
            let id = self.cursor.fetch_add(1, Ordering::Relaxed) & (self.shards.len() - 1);
            n += self.shards[id].write().expire(now, limit - n);
            if n == limit {
                break;
            }
        }
        Ok(n)
    }
    fn cut_with<R>(&self, at_cut: impl FnOnce() -> io::Result<R>) -> io::Result<(Snapshot, R)> {
        #[cfg(not(feature = "owned-root"))]
        let guards: Vec<_> = self.shards.iter().map(RwLock::read).collect();
        #[cfg(feature = "owned-root")]
        let mut guards: Vec<_> = self.shards.iter().map(RwLock::write).collect();
        self.healthy()?;
        let fence = at_cut()?;
        #[cfg(not(feature = "owned-root"))]
        let roots = guards.iter().map(|g| (**g).clone()).collect();
        #[cfg(feature = "owned-root")]
        let roots = guards.iter_mut().map(|g| g.freeze()).collect();
        Ok((
            Snapshot {
                roots,
                hash: self.hash.clone(),
                now: self.now(),
            },
            fence,
        ))
    }
    pub fn snapshot(&self) -> io::Result<Snapshot> {
        Ok(self.cut_with(|| Ok(()))?.0)
    }
    pub fn checkpoint(&self) -> io::Result<()> {
        let Some(j) = &self.journal else {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "volatile engine",
            ));
        };
        let _checkpoint = j.checkpoint.lock();
        #[cfg(feature = "offset-cut")]
        let (snapshot, cut) = self.cut_with(|| j.disk.lock().offset_cut())?;
        #[cfg(not(feature = "offset-cut"))]
        let (snapshot, cut) = {
            let reservation = {
                let d = j.disk.lock();
                self.healthy()?;
                d.reserve_cut()?
            };
            let prepared =
                reservation.prepare_checked(|| j.failed.store(true, Ordering::Release))?;
            // The journal gate leaves the cut with its roots. All shard guards
            // are released before rotation performs filesystem operations.
            let (snapshot, mut disk) = self.cut_with(|| Ok(j.disk.lock()))?;
            let rotation = disk.rotate_prepared(prepared);
            if !disk.healthy() {
                j.failed.store(true, Ordering::Release);
            }
            let cut = rotation?;
            drop(disk);
            (snapshot, cut)
        };
        cut.install(|sink| {
            snapshot.try_visit(|key, value, deadline| sink.put(key, value, deadline))
        })
    }
}

fn log_change<'a>(
    key: &'a [u8],
    edit: &'a Edit,
    physical: bool,
    seen: Option<Entry<'_>>,
) -> io::Result<Option<disk::Change<'a>>> {
    Ok(match edit {
        Edit::Keep => None,
        Edit::Put(v, d) => Some(disk::Change::Put(key, v, *d)),
        Edit::Delete => physical.then_some(disk::Change::Delete(key)),
        Edit::Deadline(d) => seen
            .filter(|r| r.deadline != *d)
            .map(|_| disk::Change::Deadline(key, *d)),
        Edit::Patch { offset, bytes } => {
            let n = seen
                .ok_or_else(|| invalid("cannot patch missing key"))?
                .value
                .len();
            if *offset > n || bytes.len() > n - offset {
                return Err(invalid("patch outside value"));
            }
            (!bytes.is_empty()).then_some(disk::Change::Patch(key, *offset, bytes))
        }
    })
}
fn apply(index: &mut Index, key: &[u8], h: u64, edit: Edit) -> Option<Row> {
    match edit {
        #[cfg(feature = "extent-cells")]
        Edit::Put(v, deadline) => index.put_input(key, h, record::Input::Owned(v), deadline),
        #[cfg(not(feature = "extent-cells"))]
        Edit::Put(v, deadline) => index.put(
            key,
            h,
            Row {
                value: Value::from_vec(v),
                deadline,
            },
        ),
        Edit::Delete => index.remove(key, h),
        Edit::Deadline(d) => {
            let ok = index.set_deadline(key, h, d);
            debug_assert!(ok);
            None
        }
        Edit::Patch { offset, bytes } => {
            let ok = index.patch(key, h, offset, &bytes);
            debug_assert!(ok);
            None
        }
        Edit::Keep => None,
    }
}
struct Plan {
    ids: SmallVec<[usize; 4]>,
    routes: SmallVec<[(usize, u64); 4]>,
}
impl Plan {
    fn new(db: &Engine, keys: &[&[u8]], distinct: bool) -> io::Result<Self> {
        if !distinct && keys.len() > 64 {
            return Err(invalid("read exceeds 64 positions"));
        }
        let mut routes: SmallVec<[_; 4]> = keys.iter().map(|k| db.route(k)).collect();
        let mut order: SmallVec<[_; 4]> = (0..keys.len()).collect();
        order.sort_unstable_by_key(|&i| (routes[i].0, routes[i].1, keys[i]));
        if distinct && order.windows(2).any(|p| keys[p[0]] == keys[p[1]]) {
            return Err(invalid("duplicate transaction key"));
        }
        let mut ids = SmallVec::new();
        for i in order {
            let id = routes[i].0;
            if ids.last() != Some(&id) {
                ids.push(id);
            }
            routes[i].0 = ids.len() - 1;
        }
        Ok(Self { ids, routes })
    }
}
pub struct Snapshot {
    roots: Vec<Index>,
    hash: RandomState,
    now: u64,
}
impl Snapshot {
    pub fn read<R>(&self, key: &[u8], f: impl FnOnce(Option<&[u8]>) -> R) -> R {
        let h = hash(&self.hash, key);
        let r = self.roots[shard(h, self.roots.len())].peek(key, h);
        f(live(r, || self.now).map(|r| r.value))
    }
    pub fn visit(&self, mut f: impl FnMut(&[u8], &[u8], u64)) {
        for root in &self.roots {
            root.scan(|k, r| {
                if r.deadline == 0 || r.deadline > self.now {
                    f(k, r.value, r.deadline);
                }
            });
        }
    }
    fn try_visit(&self, mut f: impl FnMut(&[u8], &[u8], u64) -> io::Result<()>) -> io::Result<()> {
        for root in &self.roots {
            let mut result = Ok(());
            root.scan(|k, r| {
                if result.is_ok() && (r.deadline == 0 || r.deadline > self.now) {
                    result = f(k, r.value, r.deadline);
                }
            });
            result?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../bench/sync_study.rs"]
mod sync_study;
