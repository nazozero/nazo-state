//! Single-instance, explicitly saved byte state. Mutation ACK means visible in memory.
//! A successful save installs one recoverable cut across all shards.
mod disk;
use disk::Disk;
use nazo_state::FixedClock;
use parking_lot::{Mutex, RwLock};
use std::collections::{HashMap, hash_map::RandomState};
use std::hash::BuildHasher;
use std::io;
use std::path::Path;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::{Instant, SystemTime};

type Table = HashMap<Arc<[u8]>, Record>;

#[derive(Clone)]
struct Record {
    value: Arc<Vec<u8>>,
    deadline: Option<(Instant, SystemTime)>,
}

impl Record {
    fn live(&self, now: Instant) -> bool {
        self.deadline.is_none_or(|(deadline, _)| deadline > now)
    }
}

#[derive(Clone, Copy)]
pub struct ImageLimits {
    /// Limits apply per captured shard. The byte charge counts key lengths and
    /// value backing capacities. Table capacity is bounded separately; allocator metadata is extra.
    pub entries_per_shard: usize,
    pub table_capacity_per_shard: usize,
    pub bytes_per_shard: usize,
}

impl Default for ImageLimits {
    fn default() -> Self {
        Self {
            entries_per_shard: 262_144,
            table_capacity_per_shard: 524_288,
            bytes_per_shard: 64 << 20,
        }
    }
}

enum Frozen {
    Clean,
    Image(Arc<Table>),
    OverBudget,
}

struct Shard {
    table: Arc<Table>,
    epoch: u64,
    dirty: bool,
    bytes: usize,
    frozen: Frozen,
}

impl Shard {
    // The caller owns all participant write locks before sampling epoch.
    // A transaction therefore advances every participant on the same side of the cut.
    fn advance(&mut self, epoch: u64, limits: ImageLimits) {
        if self.epoch == epoch {
            return;
        }
        self.epoch = epoch;
        self.frozen = if !self.dirty {
            Frozen::Clean
        } else if self.table.len() > limits.entries_per_shard
            || self.table.capacity() > limits.table_capacity_per_shard
            || self.bytes > limits.bytes_per_shard
        {
            Frozen::OverBudget
        } else {
            Frozen::Image(self.table.clone())
        };
        self.dirty = false;
    }

    fn apply(&mut self, key: Vec<u8>, change: Prepared) {
        match change {
            Prepared::Keep => {}
            Prepared::Remove => {
                if let Some(old) = Arc::make_mut(&mut self.table).remove(key.as_slice()) {
                    self.bytes -= key.len() + old.value.capacity();
                    self.dirty = true;
                }
            }
            Prepared::Put(record) => {
                let size = record.value.capacity();
                let key_len = key.len();
                let map = Arc::make_mut(&mut self.table);
                if let Some(old) = map.get_mut(key.as_slice()) {
                    self.bytes -= old.value.capacity();
                    *old = record;
                } else {
                    map.insert(key.into(), record);
                    self.bytes += key_len;
                }
                self.bytes += size;
                self.dirty = true;
            }
        }
    }

    fn get(&self, key: &[u8], now: Instant) -> Option<&[u8]> {
        self.table
            .get(key)
            .filter(|r| r.live(now))
            .map(|r| r.value.as_slice())
    }
}

pub enum Change {
    Keep,
    Remove,
    Put(Vec<u8>, Option<Instant>),
}

enum Prepared {
    Keep,
    Remove,
    Put(Record),
}

struct SaveState {
    disk: Disk,
    failed: bool,
}

pub struct ImageStore {
    shards: Box<[RwLock<Shard>]>,
    hash: RandomState,
    clock: FixedClock,
    limits: ImageLimits,
    epoch: AtomicU64,
    // Keep the directory lock after ambiguous I/O until this instance closes.
    disk: Mutex<SaveState>,
}

impl ImageStore {
    pub fn open(path: impl AsRef<Path>, shards: usize) -> io::Result<Self> {
        Self::open_with_limits(path, shards, ImageLimits::default())
    }

    pub fn open_with_limits(
        path: impl AsRef<Path>,
        count: usize,
        limits: ImageLimits,
    ) -> io::Result<Self> {
        if !count.is_power_of_two() || count > 4096 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected 1 to 4096 shards (power of two)",
            ));
        }
        let hash = RandomState::new();
        let clock = FixedClock::new();
        let now = Instant::now();
        let wall = clock
            .to_wall(now)
            .ok_or_else(|| io::Error::other("clock range"))?;
        let mut shards: Box<[_]> = (0..count)
            .map(|_| {
                RwLock::new(Shard {
                    table: Arc::new(Table::new()),
                    epoch: 0,
                    dirty: false,
                    bytes: 0,
                    frozen: Frozen::Clean,
                })
            })
            .collect();
        let mut bad_data = false;
        let mut had_records = false;
        let disk = Disk::open(path.as_ref(), count, |key, value, absolute| {
            had_records = true;
            let deadline = match absolute {
                Some(t) if t <= wall => return,
                Some(t) => match clock.to_instant(t) {
                    Some(i) => Some((i, t)),
                    None => {
                        bad_data = true;
                        return;
                    }
                },
                None => None,
            };
            let id = hash.hash_one(key.as_slice()) as usize & (count - 1);
            let shard = shards[id].get_mut();
            if shard.table.contains_key(key.as_slice()) {
                bad_data = true;
                return;
            }
            shard.apply(
                key,
                Prepared::Put(Record {
                    value: Arc::new(value),
                    deadline,
                }),
            );
        })?;
        if bad_data {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "duplicate key or deadline out of range",
            ));
        }
        // A new process has a fresh keyed hash. Rebase every on-disk shard at the
        // next save, even shards which now contain zero records.
        if had_records {
            for shard in &mut shards {
                shard.get_mut().dirty = true;
            }
        }
        Ok(Self {
            shards,
            hash,
            clock,
            limits,
            epoch: AtomicU64::new(0),
            disk: Mutex::new(SaveState {
                disk,
                failed: false,
            }),
        })
    }

    fn index(&self, key: &[u8]) -> usize {
        self.hash.hash_one(key) as usize & (self.shards.len() - 1)
    }

    pub fn read<R>(&self, key: &[u8], read: impl FnOnce(Option<&[u8]>) -> R) -> R {
        let shard = self.shards[self.index(key)].read();
        read(shard.get(key, Instant::now()))
    }

    pub fn insert(&self, key: Vec<u8>, value: Vec<u8>) {
        self.modify(
            key,
            Prepared::Put(Record {
                value: Arc::new(value),
                deadline: None,
            }),
        );
    }

    pub fn insert_until(&self, key: Vec<u8>, value: Vec<u8>, until: Instant) -> io::Result<()> {
        self.modify(key, self.prepare(Change::Put(value, Some(until)))?);
        Ok(())
    }

    pub fn remove(&self, key: Vec<u8>) {
        self.modify(key, Prepared::Remove);
    }

    fn prepare(&self, change: Change) -> io::Result<Prepared> {
        Ok(match change {
            Change::Keep => Prepared::Keep,
            Change::Remove => Prepared::Remove,
            Change::Put(value, deadline) => {
                let deadline = deadline
                    .map(|i| {
                        self.clock
                            .to_wall(i)
                            .map(|t| (i, t))
                            .ok_or_else(|| io::Error::other("clock range"))
                    })
                    .transpose()?;
                Prepared::Put(Record {
                    value: Arc::new(value),
                    deadline,
                })
            }
        })
    }

    fn modify(&self, key: Vec<u8>, change: Prepared) {
        let mut shard = self.shards[self.index(&key)].write();
        shard.advance(self.epoch.load(Ordering::Acquire), self.limits);
        shard.apply(key, change);
    }

    /// An atomic two-key callback. Re-entry from a callback is unsupported.
    pub fn transaction<R>(
        &self,
        keys: [Vec<u8>; 2],
        update: impl FnOnce([Option<&[u8]>; 2]) -> ([Change; 2], R),
    ) -> io::Result<R> {
        self.transaction_with_clock(keys, Instant::now, update)
    }

    // Sample the TTL observation between two matching epoch reads. A cut
    // between the first read and the clock cannot admit a post-cut observation
    // to the old generation. No callback runs until the sample is stable.
    fn epoch_time(&self, mut clock: impl FnMut() -> Instant) -> (u64, Instant) {
        loop {
            let epoch = self.epoch.load(Ordering::Acquire);
            let now = clock();
            if self.epoch.load(Ordering::Acquire) == epoch {
                return (epoch, now);
            }
        }
    }

    fn transaction_with_clock<R>(
        &self,
        keys: [Vec<u8>; 2],
        clock: impl FnMut() -> Instant,
        update: impl FnOnce([Option<&[u8]>; 2]) -> ([Change; 2], R),
    ) -> io::Result<R> {
        if keys[0] == keys[1] {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "duplicate transaction key",
            ));
        }
        let [a, b] = keys.each_ref().map(|k| self.index(k));
        let mut low = self.shards[a.min(b)].write();
        let mut high = (a != b).then(|| self.shards[a.max(b)].write());
        let (epoch, now) = self.epoch_time(clock);
        low.advance(epoch, self.limits);
        if let Some(shard) = high.as_mut() {
            shard.advance(epoch, self.limits);
        }
        let get = |id, key: &[u8]| {
            if id == a.min(b) {
                low.get(key, now)
            } else {
                high.as_ref().unwrap().get(key, now)
            }
        };
        let ([left, right], result) = update([get(a, &keys[0]), get(b, &keys[1])]);
        // Both deadlines must convert before the first mutation.
        let changes = [self.prepare(left)?, self.prepare(right)?];
        for ((key, id), change) in keys.into_iter().zip([a, b]).zip(changes) {
            if id == a.min(b) {
                low.apply(key, change);
            } else {
                high.as_mut().unwrap().apply(key, change);
            }
        }
        Ok(result)
    }

    fn abandon_cut(&self, epoch: u64) {
        for lock in &self.shards {
            let mut shard = lock.write();
            shard.epoch = epoch;
            shard.dirty = true;
            shard.frozen = Frozen::Clean;
        }
    }

    /// Reclaim expired entries. Each shard is independent and observes a single
    /// sampled time. Recovery also evaluates the original absolute deadlines.
    pub fn sweep_expired(&self) -> usize {
        let mut removed = 0;
        for lock in &self.shards {
            let mut shard = lock.write();
            let (epoch, now) = self.epoch_time(Instant::now);
            shard.advance(epoch, self.limits);
            let mut expired_bytes = 0;
            let old_len = shard.table.len();
            Arc::make_mut(&mut shard.table).retain(|k, r| {
                if r.live(now) {
                    return true;
                }
                expired_bytes += k.len() + r.value.capacity();
                false
            });
            let count = old_len - shard.table.len();
            shard.bytes -= expired_bytes;
            shard.dirty |= count > 0;
            removed += count;
        }
        removed
    }

    /// Release inactive on-disk images, including large values from the previous cut.
    pub fn reclaim_inactive(&self) -> io::Result<()> {
        let handle = self.disk.lock();
        if handle.failed {
            return Err(io::Error::other("save failed; reopen the store"));
        }
        handle.disk.reclaim_inactive()
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_at_cut(|| {})
    }

    fn save_at_cut(&self, after_cut: impl FnOnce()) -> io::Result<()> {
        let mut handle = self.disk.lock();
        if handle.failed {
            return Err(io::Error::other("save failed; reopen the store"));
        }
        let cut_time = Instant::now();
        let previous = self
            .epoch
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_add(1))
            .map_err(|_| io::Error::other("snapshot epoch exhausted"))?;
        let epoch = previous + 1;
        after_cut();
        let mut updates = Vec::new();
        for (id, lock) in self.shards.iter().enumerate() {
            let frozen = {
                let mut shard = lock.write();
                shard.advance(epoch, self.limits);
                std::mem::replace(&mut shard.frozen, Frozen::Clean)
            };
            match frozen {
                Frozen::Clean => {}
                Frozen::OverBudget => {
                    self.abandon_cut(epoch);
                    return Err(io::Error::other("snapshot exceeds configured shard limit"));
                }
                Frozen::Image(map) => {
                    let records = map
                        .iter()
                        .filter(|(_, r)| r.live(cut_time))
                        .map(|(k, r)| (k.as_ref(), r.value.as_slice(), r.deadline.map(|d| d.1)));
                    match handle.disk.write_shard(id, records) {
                        Ok(slot) => updates.push((id, slot)),
                        Err(e) => {
                            handle.failed = true;
                            self.abandon_cut(epoch);
                            return Err(e);
                        }
                    }
                }
            }
        }
        if !updates.is_empty() {
            if let Err(e) = handle.disk.publish(updates) {
                handle.failed = true;
                self.abandon_cut(epoch);
                return Err(e);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    struct Directory(PathBuf);
    impl Directory {
        fn new() -> Self {
            static N: AtomicU64 = AtomicU64::new(0);
            let mut path = std::env::temp_dir();
            path.push(format!(
                "nazo-image-test-{}-{}",
                std::process::id(),
                N.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn value(db: &ImageStore, k: &[u8]) -> Option<Vec<u8>> {
        db.read(k, |v| v.map(<[u8]>::to_vec))
    }
    fn keys_on_different_shards(db: &ImageStore) -> [Vec<u8>; 3] {
        let mut keys: Vec<Vec<u8>> = Vec::new();
        for k in 0u64.. {
            let bytes = k.to_le_bytes().to_vec();
            if keys.iter().all(|other| db.index(other) != db.index(&bytes)) {
                keys.push(bytes);
                if keys.len() == 3 {
                    break;
                }
            }
        }
        keys.try_into().unwrap()
    }
    fn copy_image(from: &Path, to: &Path) {
        for entry in fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name() != ".lock" {
                fs::copy(entry.path(), to.join(entry.file_name())).unwrap();
            }
        }
    }

    #[test]
    fn cut_includes_admitted_old_writer_and_excludes_its_dependent_successor() {
        let path = Directory::new();
        let db = ImageStore::open(&path.0, 8).unwrap();
        let [a, b, c] = keys_on_different_shards(&db);
        for key in [&a, &b, &c] {
            db.insert(key.clone(), vec![0]);
        }
        db.save().unwrap();
        thread::scope(|scope| {
            let (entered, wait_entered) = mpsc::channel();
            let (finish, go) = mpsc::channel();
            let (cut, wait_cut) = mpsc::channel();
            let (scanned, go_scan) = mpsc::channel();
            let store = &db;
            let keys = [a.clone(), b.clone()];
            let first = scope.spawn(move || {
                store
                    .transaction(keys, move |old| {
                        assert_eq!(old, [Some([0].as_slice()); 2]);
                        entered.send(()).unwrap();
                        go.recv().unwrap();
                        ([Change::Put(vec![1], None), Change::Put(vec![1], None)], ())
                    })
                    .unwrap()
            });
            wait_entered.recv().unwrap();
            let saver = scope.spawn(move || {
                store
                    .save_at_cut(move || {
                        cut.send(()).unwrap();
                        go_scan.recv().unwrap();
                    })
                    .unwrap()
            });
            wait_cut.recv().unwrap();
            finish.send(()).unwrap();
            first.join().unwrap();
            db.transaction([a.clone(), c.clone()], |old| {
                assert_eq!(old[0], Some([1].as_slice()));
                ([Change::Remove, Change::Put(vec![2], None)], ())
            })
            .unwrap();
            assert_eq!(value(&db, &a), None);
            assert_eq!(value(&db, &c), Some(vec![2]));
            scanned.send(()).unwrap();
            saver.join().unwrap();
        });
        drop(db);
        let reopened = ImageStore::open(&path.0, 8).unwrap();
        for key in [a, b] {
            assert_eq!(value(&reopened, &key), Some(vec![1]));
        }
        assert_eq!(value(&reopened, &c), Some(vec![0]));
    }

    #[test]
    fn each_saved_cut_is_atomic_while_writer_keeps_running() {
        let path = Directory::new();
        let db = ImageStore::open(&path.0, 8).unwrap();
        let [a, b, c] = keys_on_different_shards(&db);
        for key in [&a, &b, &c] {
            db.insert(key.clone(), 0u64.to_le_bytes().to_vec());
        }
        let done = AtomicBool::new(false);
        let (started, wait) = mpsc::channel();
        let n = |v: Option<&[u8]>| u64::from_le_bytes(v.unwrap().try_into().unwrap());
        thread::scope(|scope| {
            struct Stop<'a>(&'a AtomicBool);
            impl Drop for Stop<'_> {
                fn drop(&mut self) {
                    self.0.store(true, Ordering::Release);
                }
            }
            let _stop = Stop(&done);
            scope.spawn(|| {
                let mut version = 0u64;
                while !done.load(Ordering::Acquire) {
                    version += 1;
                    db.transaction([a.clone(), b.clone()], |_| {
                        let put = || Change::Put(version.to_le_bytes().to_vec(), None);
                        ([put(), put()], ())
                    })
                    .unwrap();
                    db.transaction([b.clone(), c.clone()], |old| {
                        let observed = n(old[0]);
                        (
                            [
                                Change::Keep,
                                Change::Put(observed.to_le_bytes().to_vec(), None),
                            ],
                            (),
                        )
                    })
                    .unwrap();
                    if version == 1 {
                        started.send(()).unwrap();
                    }
                }
            });
            wait.recv().unwrap();
            // Copy only after successful publication. Business writers continue
            // while the independent observer reopens and checks each disk image.
            let mut ok = true;
            for _ in 0..24 {
                db.save().unwrap();
                let replica = Directory::new();
                copy_image(&path.0, &replica.0);
                let opened = ImageStore::open(&replica.0, 8).unwrap();
                let values = [&a, &b, &c].map(|key| opened.read(key, n));
                ok &= values[0] == values[1] && values[2] <= values[1];
            }
            done.store(true, Ordering::Release);
            assert!(ok);
        });
    }

    #[test]
    fn bounded_capture_retries_and_preserves_prior_root() {
        let p = Directory::new();
        let db = ImageStore::open_with_limits(
            &p.0,
            1,
            ImageLimits {
                entries_per_shard: 2,
                table_capacity_per_shard: 16,
                bytes_per_shard: 8,
            },
        )
        .unwrap();
        db.insert(vec![1], vec![0; 7]); // exactly 8 bytes
        db.save().unwrap();
        db.insert(vec![2], vec![0]);
        assert!(db.save().is_err());
        let duplicate = Directory::new();
        copy_image(&p.0, &duplicate.0);
        let old = ImageStore::open(&duplicate.0, 1).unwrap();
        assert_eq!(value(&old, &[1]), Some(vec![0; 7]));
        assert_eq!(value(&old, &[2]), None);
        assert_eq!(value(&db, &[2]), Some(vec![0]));
        db.remove(vec![1]);
        db.save().unwrap();
        drop(db);
        let new = ImageStore::open(&p.0, 1).unwrap();
        assert_eq!(value(&new, &[1]), None);
        assert_eq!(value(&new, &[2]), Some(vec![0]));
    }

    #[test]
    fn ttl_cut_exact_equality_and_recovery_after_deadline() {
        let p = Directory::new();
        let db = ImageStore::open(&p.0, 1).unwrap();
        let now = Instant::now();
        let deadline = now + Duration::from_millis(100);
        db.insert_until(vec![1], vec![1], deadline).unwrap();
        {
            let shard = db.shards[0].read();
            assert_eq!(
                shard.get(&[1], deadline - Duration::from_nanos(1)),
                Some([1u8].as_slice())
            );
            assert_eq!(shard.get(&[1], deadline), None);
        }
        db.save().unwrap();
        thread::sleep(
            deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(2),
        );
        assert_eq!(db.sweep_expired(), 1);
        drop(db); // expiration independently holds on the saved image
        let db = ImageStore::open(&p.0, 1).unwrap();
        assert_eq!(value(&db, &[1]), None);
    }

    #[test]
    fn ttl_observation_across_epoch_switch_retries_before_the_callback() {
        let p = Directory::new();
        let db = ImageStore::open(&p.0, 8).unwrap();
        let [expiring, marker, _] = keys_on_different_shards(&db);
        let deadline = Instant::now() + Duration::from_secs(60);
        db.insert_until(expiring.clone(), vec![1], deadline)
            .unwrap();
        db.insert(marker.clone(), vec![0]);
        db.save().unwrap();
        thread::scope(|scope| {
            let (sampling, first_read) = mpsc::channel();
            let (cut, after_cut) = mpsc::channel();
            let store = &db;
            let pair = [expiring.clone(), marker.clone()];
            let worker = scope.spawn(move || {
                let mut first_sample = true;
                let mut callbacks = 0;
                store
                    .transaction_with_clock(
                        pair,
                        || {
                            if first_sample {
                                first_sample = false;
                                sampling.send(()).unwrap();
                                after_cut.recv().unwrap();
                            }
                            // Make the observation exactly at expiration. This clock
                            // injection needs no sleep or scheduler timing assumptions.
                            deadline
                        },
                        |values| {
                            callbacks += 1;
                            assert_eq!(values[0], None);
                            ([Change::Keep, Change::Put(vec![1], None)], ())
                        },
                    )
                    .unwrap();
                assert_eq!(callbacks, 1);
            });
            first_read.recv().unwrap();
            db.save_at_cut(move || cut.send(()).unwrap()).unwrap();
            worker.join().unwrap();
        });
        assert_eq!(value(&db, &marker), Some(vec![1]));
        drop(db);
        let db = ImageStore::open(&p.0, 8).unwrap();
        assert_eq!(value(&db, &marker), Some(vec![0]));
    }

    #[test]
    fn reopening_and_resaving_does_not_resurrect_old_routing() {
        let p = Directory::new();
        let keys: Vec<_> = (0u64..96).map(|v| v.to_le_bytes().to_vec()).collect();
        let mut db = ImageStore::open(&p.0, 8).unwrap();
        for k in &keys {
            db.insert(k.clone(), k.clone());
        }
        db.save().unwrap();
        for round in 0..4 {
            drop(db);
            db = ImageStore::open(&p.0, 8).unwrap();
            for k in &keys[round * 24..(round + 1) * 24] {
                db.remove(k.clone());
            }
            db.save().unwrap();
        }
        drop(db);
        let db = ImageStore::open(&p.0, 8).unwrap();
        for k in keys {
            assert_eq!(value(&db, &k), None);
        }
    }

    #[test]
    fn duplicate_and_panicking_callback_leave_state_intact() {
        let p = Directory::new();
        let db = ImageStore::open(&p.0, 1).unwrap();
        db.insert(vec![1], vec![3]);
        assert!(
            db.transaction::<()>([vec![1], vec![1]], |_| unreachable!())
                .is_err()
        );
        let calls = std::cell::Cell::new(0);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            db.transaction::<()>([vec![1], vec![2]], |_| {
                calls.set(calls.get() + 1);
                panic!("abort");
            })
        }));
        assert!(result.is_err());
        assert_eq!(calls.get(), 1);
        db.save().unwrap();
        drop(db);
        let db = ImageStore::open(&p.0, 1).unwrap();
        assert_eq!(value(&db, &[1]), Some(vec![3]));
        assert_eq!(value(&db, &[2]), None);
    }
}
