use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufWriter, Read, Write},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

pub struct Value(Box<[u8]>); // No Clone bound or implementation; byte copies are explicit.
impl std::ops::Deref for Value {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}
impl std::ops::DerefMut for Value {
    fn deref_mut(&mut self) -> &mut [u8] {
        &mut self.0
    }
}
impl AsRef<[u8]> for Value {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}
impl From<&[u8]> for Value {
    fn from(v: &[u8]) -> Self {
        Self(v.into())
    }
}
struct Shard {
    values: HashMap<u64, Value>,
    undo: HashMap<u64, Option<Value>>,
    epoch: u64,
    captured: bool,
    cow_bytes: u64,
    undo_bytes: usize,
}
pub struct Store {
    shards: Vec<Mutex<Shard>>,
    epoch: AtomicU64,
    snapshot: Mutex<()>,
    cancelled: AtomicBool,
    max_records: usize,
    max_bytes: usize,
}
impl Store {
    pub fn new(n: usize, max_records: usize, max_bytes: usize) -> Self {
        assert!(n > 0);
        Self {
            shards: (0..n)
                .map(|_| {
                    Mutex::new(Shard {
                        values: HashMap::new(),
                        undo: HashMap::new(),
                        epoch: 0,
                        captured: true,
                        cow_bytes: 0,
                        undo_bytes: 0,
                    })
                })
                .collect(),
            epoch: AtomicU64::new(0),
            snapshot: Mutex::new(()),
            cancelled: AtomicBool::new(false),
            max_records,
            max_bytes,
        }
    }
    fn shard(&self, k: u64) -> usize {
        k as usize % self.shards.len()
    }
    fn prepare(&self, s: &mut Shard, epoch: u64, k: u64) {
        if s.epoch != epoch {
            s.epoch = epoch;
            s.captured = false;
            s.undo.clear();
            s.undo_bytes = 0;
        }
        if s.captured || self.cancelled.load(Ordering::SeqCst) || s.undo.contains_key(&k) {
            return;
        }
        let bytes = s.values.get(&k).map_or(0, |v| v.len());
        if s.undo.len() >= self.max_records || bytes > self.max_bytes.saturating_sub(s.undo_bytes) {
            self.cancelled.store(true, Ordering::SeqCst);
            return;
        }
        let old = s.values.get(&k).map(|v| v.as_ref().into());
        s.cow_bytes += bytes as u64;
        s.undo_bytes += bytes;
        s.undo.insert(k, old);
    }
    pub fn put(&self, k: u64, value: Value) {
        let mut s = self.shards[self.shard(k)].lock().unwrap();
        let e = self.epoch.load(Ordering::SeqCst);
        self.prepare(&mut s, e, k);
        s.values.insert(k, value);
    }
    pub fn delete(&self, k: u64) {
        let mut s = self.shards[self.shard(k)].lock().unwrap();
        let e = self.epoch.load(Ordering::SeqCst);
        self.prepare(&mut s, e, k);
        s.values.remove(&k);
    }
    pub fn read(&self, k: u64) -> Option<Vec<u8>> {
        self.shards[self.shard(k)]
            .lock()
            .unwrap()
            .values
            .get(&k)
            .map(|v| v.to_vec())
    }
    // Callback runs after all locks and epoch sampling; it is test instrumentation only.
    fn pair_inner<F: FnOnce()>(&self, a: u64, b: u64, hook: F) -> bool {
        assert_ne!(a, b);
        let ia = self.shard(a);
        let ib = self.shard(b);
        let lo = ia.min(ib);
        let hi = ia.max(ib);
        let mut first = self.shards[lo].lock().unwrap();
        let mut second = if hi != lo {
            Some(self.shards[hi].lock().unwrap())
        } else {
            None
        };
        let epoch = self.epoch.load(Ordering::SeqCst);
        hook();
        let av = if ia == lo {
            first.values.get(&a)
        } else {
            second.as_ref().unwrap().values.get(&a)
        };
        let bv = if ib == lo {
            first.values.get(&b)
        } else {
            second.as_ref().unwrap().values.get(&b)
        };
        let (Some(av), Some(bv)) = (av, bv) else {
            return false;
        };
        let x = u64::from_le_bytes(av[..8].try_into().unwrap());
        let y = u64::from_le_bytes(bv[..8].try_into().unwrap());
        if x == 0 || y == u64::MAX {
            return false;
        };
        let mut xval: Value = av.as_ref().into();
        let mut yval: Value = bv.as_ref().into();
        xval[..8].copy_from_slice(&(x - 1).to_le_bytes());
        yval[..8].copy_from_slice(&(y + 1).to_le_bytes());
        if ia == lo {
            self.prepare(&mut first, epoch, a);
            first.values.insert(a, xval);
        } else {
            let s = second.as_mut().unwrap();
            self.prepare(s, epoch, a);
            s.values.insert(a, xval);
        }
        if ib == lo {
            self.prepare(&mut first, epoch, b);
            first.values.insert(b, yval);
        } else {
            let s = second.as_mut().unwrap();
            self.prepare(s, epoch, b);
            s.values.insert(b, yval);
        }
        true
    }
    pub fn transfer(&self, a: u64, b: u64) -> bool {
        self.pair_inner(a, b, || {})
    }
    pub fn cow_bytes(&self) -> u64 {
        self.shards
            .iter()
            .map(|s| s.lock().unwrap().cow_bytes)
            .sum()
    }
    // A snapshot is single-manager. Old transactions sampled before the switch
    // retain all their locks through publication, so scanning waits for them.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let _manager = self.snapshot.lock().unwrap();
        if self.epoch.load(Ordering::SeqCst) == u64::MAX {
            return Err(io::Error::other("epoch exhausted"));
        }
        let mut out = BufWriter::new(File::create_new(path)?);
        self.cancelled.store(false, Ordering::SeqCst);
        let old = self
            .epoch
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |v| v.checked_add(1))
            .map_err(|_| io::Error::other("epoch exhausted"))?;
        let e = old + 1;
        let result = (|| -> io::Result<()> {
            out.write_all(b"EPOCH001")?;
            for lock in &self.shards {
                let mut s = lock.lock().unwrap();
                if self.cancelled.load(Ordering::SeqCst) {
                    return Err(io::Error::other("snapshot budget exceeded"));
                }
                if s.epoch != e {
                    s.epoch = e;
                    s.captured = false;
                    s.undo.clear();
                    s.undo_bytes = 0;
                }
                // Build only this shard's serialized cut while holding its lock.
                let mut bytes = Vec::new();
                for (&k, v) in &s.values {
                    if !s.undo.contains_key(&k) {
                        write_record(&mut bytes, k, v)?;
                    }
                }
                for (&k, old) in &s.undo {
                    if let Some(v) = old {
                        write_record(&mut bytes, k, v)?;
                    }
                }
                s.captured = true;
                s.undo.clear();
                s.undo_bytes = 0;
                drop(s);
                out.write_all(&bytes)?;
            }
            if self.cancelled.load(Ordering::SeqCst) {
                return Err(io::Error::other("snapshot budget exceeded"));
            }
            out.flush()?;
            out.get_ref().sync_all()
        })();
        if result.is_err() {
            // Prevent a failed snapshot from leaving indefinite first-write logging.
            for lock in &self.shards {
                let mut s = lock.lock().unwrap();
                if s.epoch != e {
                    s.epoch = e;
                }
                s.captured = true;
                s.undo.clear();
                s.undo_bytes = 0;
            }
            drop(out);
            let _ = std::fs::remove_file(path);
        }
        result
    }
    pub fn recover(
        path: &Path,
        n: usize,
        max_records: usize,
        max_bytes: usize,
    ) -> io::Result<Self> {
        let mut f = File::open(path)?;
        let mut data = Vec::new();
        f.read_to_end(&mut data)?;
        if !data.starts_with(b"EPOCH001") {
            return Err(io::Error::other("bad header"));
        }
        let db = Self::new(n, max_records, max_bytes);
        let mut i = 8;
        while i < data.len() {
            if data.len() - i < 12 {
                return Err(io::Error::other("truncated record"));
            }
            let k = u64::from_le_bytes(data[i..i + 8].try_into().unwrap());
            let len = u32::from_le_bytes(data[i + 8..i + 12].try_into().unwrap()) as usize;
            i += 12;
            if len < 8 || len > data.len() - i {
                return Err(io::Error::other("bad length"));
            }
            let mut s = db.shards[db.shard(k)].lock().unwrap();
            if s.values.insert(k, data[i..i + len].into()).is_some() {
                return Err(io::Error::other("duplicate key"));
            }
            i += len;
        }
        Ok(db)
    }
}
fn write_record(w: &mut impl Write, k: u64, v: &[u8]) -> io::Result<()> {
    let len = u32::try_from(v.len()).map_err(|_| io::Error::other("value too large"))?;
    w.write_all(&k.to_le_bytes())?;
    w.write_all(&len.to_le_bytes())?;
    w.write_all(v)
}
pub fn value(n: u64, size: usize) -> Value {
    assert!(size >= 8);
    let mut x = vec![0; size];
    x[..8].copy_from_slice(&n.to_le_bytes());
    Value(x.into_boxed_slice())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{Arc, mpsc},
        thread,
        time::{Duration, SystemTime, UNIX_EPOCH},
    };
    fn path() -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "epoch-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }
    fn num(db: &Store, k: u64) -> u64 {
        u64::from_le_bytes(db.read(k).unwrap()[..8].try_into().unwrap())
    }
    #[test]
    fn old_transaction_and_new_changes_observe_cut() {
        let s = Arc::new(Store::new(8, 10000, 1_000_000));
        s.put(1, value(10, 16));
        s.put(2, value(0, 16));
        s.put(3, value(8, 16));
        let (in_tx, in_rx) = mpsc::channel();
        let (go_tx, go_rx) = mpsc::channel();
        let worker = {
            let s = s.clone();
            thread::spawn(move || {
                s.pair_inner(1, 2, || {
                    in_tx.send(()).unwrap();
                    go_rx.recv().unwrap();
                })
            })
        };
        in_rx.recv().unwrap();
        let p = path();
        let q = p.clone();
        let save = {
            let s = s.clone();
            thread::spawn(move || s.save(&q).unwrap())
        };
        while s.epoch.load(Ordering::SeqCst) == 0 {
            thread::sleep(Duration::from_millis(1));
        }
        s.delete(3);
        s.put(4, value(99, 16));
        go_tx.send(()).unwrap();
        assert!(worker.join().unwrap());
        save.join().unwrap();
        let r = Store::recover(&p, 8, 10000, 1_000_000).unwrap();
        assert_eq!((num(&r, 1), num(&r, 2), num(&r, 3)), (9, 1, 8));
        assert!(r.read(4).is_none());
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn deferred_new_keys_accumulate_then_release() {
        let s = Arc::new(Store::new(8, 10000, 1_000_000));
        s.put(0, value(10, 16));
        s.put(1, value(0, 16));
        let (in_tx, in_rx) = mpsc::channel();
        let (go_tx, go_rx) = mpsc::channel();
        let worker = {
            let s = s.clone();
            thread::spawn(move || {
                s.pair_inner(0, 1, || {
                    in_tx.send(()).unwrap();
                    go_rx.recv().unwrap();
                })
            })
        };
        in_rx.recv().unwrap();
        let p = path();
        let q = p.clone();
        let save = {
            let s = s.clone();
            thread::spawn(move || s.save(&q).unwrap())
        };
        while s.epoch.load(Ordering::SeqCst) == 0 {
            thread::sleep(Duration::from_millis(1));
        }
        for i in 0..5000 {
            s.put(2 + 8 * i, value(i, 16));
        }
        assert_eq!(s.shards[2].lock().unwrap().undo.len(), 5000);
        go_tx.send(()).unwrap();
        assert!(worker.join().unwrap());
        save.join().unwrap();
        assert_eq!(s.shards[2].lock().unwrap().undo.len(), 0);
        let r = Store::recover(&p, 8, 10000, 1_000_000).unwrap();
        assert!(r.read(2).is_none());
        std::fs::remove_file(p).unwrap();
    }
    fn held_snapshot(
        s: &Arc<Store>,
        p: std::path::PathBuf,
    ) -> (
        mpsc::Sender<()>,
        thread::JoinHandle<bool>,
        thread::JoinHandle<io::Result<()>>,
    ) {
        let (entered_tx, entered_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let w = {
            let s = s.clone();
            thread::spawn(move || {
                s.pair_inner(0, 1, || {
                    entered_tx.send(()).unwrap();
                    release_rx.recv().unwrap();
                })
            })
        };
        entered_rx.recv().unwrap();
        let prior = s.epoch.load(Ordering::SeqCst);
        let save = {
            let s = s.clone();
            thread::spawn(move || s.save(&p))
        };
        while s.epoch.load(Ordering::SeqCst) == prior {
            thread::sleep(Duration::from_millis(1));
        }
        (release_tx, w, save)
    }
    #[test]
    fn record_budget_cancels_with_5000_writes_then_next_save_recovers() {
        let s = Arc::new(Store::new(8, 8, 4096));
        s.put(0, value(2, 16));
        s.put(1, value(0, 16));
        let previous = path();
        s.save(&previous).unwrap();
        let manifest = path();
        std::fs::write(&manifest, previous.to_string_lossy().as_bytes()).unwrap();
        let before = std::fs::read(&manifest).unwrap();
        let failed = path();
        let (release, w, save) = held_snapshot(&s, failed.clone());
        for i in 0..5000 {
            s.put(2 + 8 * i, value(i, 16));
        }
        {
            let shard = s.shards[2].lock().unwrap();
            assert_eq!(shard.undo.len(), 8);
            assert_eq!(shard.undo_bytes, 0);
        }
        assert!(s.cancelled.load(Ordering::SeqCst));
        release.send(()).unwrap();
        assert!(w.join().unwrap());
        assert!(save.join().unwrap().is_err());
        assert!(!failed.exists());
        assert_eq!(std::fs::read(&manifest).unwrap(), before);
        let old = Store::recover(&previous, 8, 8, 4096).unwrap();
        assert!(old.read(2).is_none());
        let next = path();
        s.save(&next).unwrap();
        let recovered = Store::recover(&next, 8, 8, 4096).unwrap();
        for i in 0..5000 {
            assert_eq!(num(&recovered, 2 + 8 * i), i);
        }
        assert!(!s.cancelled.load(Ordering::SeqCst));
        std::fs::remove_file(previous).unwrap();
        std::fs::remove_file(next).unwrap();
        std::fs::remove_file(manifest).unwrap();
    }
    #[test]
    fn exact_record_boundary_succeeds_and_retains_cut() {
        let s = Arc::new(Store::new(8, 2, 0));
        s.put(0, value(2, 16));
        s.put(1, value(0, 16));
        let p = path();
        let (release, w, save) = held_snapshot(&s, p.clone());
        s.put(2, value(1, 16));
        s.put(10, value(2, 16));
        s.put(2, value(3, 16));
        assert_eq!(s.shards[2].lock().unwrap().undo.len(), 2);
        assert!(!s.cancelled.load(Ordering::SeqCst));
        release.send(()).unwrap();
        assert!(w.join().unwrap());
        save.join().unwrap().unwrap();
        let r = Store::recover(&p, 8, 2, 0).unwrap();
        assert!(r.read(2).is_none() && r.read(10).is_none());
        std::fs::remove_file(p).unwrap();
    }
    #[test]
    fn byte_budget_exact_then_one_more_cancels() {
        let s = Arc::new(Store::new(8, 10, 8192));
        s.put(0, value(2, 16));
        s.put(1, value(0, 16));
        for i in 0..3 {
            s.put(2 + 8 * i, value(i, 4096));
        }
        let p = path();
        let (release, w, save) = held_snapshot(&s, p.clone());
        s.put(2, value(10, 4096));
        s.put(10, value(11, 4096));
        s.put(2, value(12, 4096));
        {
            let shard = s.shards[2].lock().unwrap();
            assert_eq!(shard.undo.len(), 2);
            assert_eq!(shard.undo_bytes, 8192);
        }
        assert!(!s.cancelled.load(Ordering::SeqCst));
        s.delete(18);
        assert!(s.cancelled.load(Ordering::SeqCst));
        {
            let shard = s.shards[2].lock().unwrap();
            assert_eq!(shard.undo_bytes, 8192);
            assert_eq!(shard.undo.len(), 2);
        }
        release.send(()).unwrap();
        assert!(w.join().unwrap());
        assert!(save.join().unwrap().is_err());
        assert!(!p.exists());
        let next = path();
        s.save(&next).unwrap();
        let r = Store::recover(&next, 8, 10, 8192).unwrap();
        assert_eq!(num(&r, 2), 12);
        assert_eq!(num(&r, 10), 11);
        assert!(r.read(18).is_none());
        std::fs::remove_file(next).unwrap();
    }
    #[test]
    fn epoch_exhaustion_fails_closed_without_creating_file() {
        let s = Store::new(8, 1, 1);
        s.epoch.store(u64::MAX - 1, Ordering::SeqCst);
        let p = path();
        s.save(&p).unwrap();
        assert_eq!(s.epoch.load(Ordering::SeqCst), u64::MAX);
        let next = path();
        assert!(s.save(&next).is_err());
        assert_eq!(s.epoch.load(Ordering::SeqCst), u64::MAX);
        assert!(!next.exists());
        std::fs::remove_file(p).unwrap();
    }
}
