#[allow(dead_code)]
#[path = "../closed/config.rs"]
mod config;
mod packed;
use config::{Config, Data, Rng, fingerprint};
use nazo_state::{Change, Store};
use packed::{Absolute, Deadline, Packed, Study};
use serde_json::json;
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::Barrier;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

type Key = [u8; 16];
type Val = Vec<u8>;
const READS: usize = 2_097_152;

static ENABLE: AtomicBool = AtomicBool::new(false);
static COUNT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
struct Meter;
#[global_allocator]
static ALLOC: Meter = Meter;
unsafe impl GlobalAlloc for Meter {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        if ENABLE.load(Relaxed) {
            COUNT[0].fetch_add(1, Relaxed);
            COUNT[3].fetch_add(l.size() as u64, Relaxed);
        }
        unsafe { System.alloc(l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        if ENABLE.load(Relaxed) {
            COUNT[1].fetch_add(1, Relaxed);
            COUNT[3].fetch_add(n as u64, Relaxed);
        }
        unsafe { System.realloc(p, l, n) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        if ENABLE.load(Relaxed) {
            COUNT[2].fetch_add(1, Relaxed);
        }
        unsafe { System.dealloc(p, l) }
    }
}
fn meter<T>(f: impl FnOnce() -> T) -> (T, [u64; 4]) {
    for n in &COUNT {
        n.store(0, Relaxed);
    }
    ENABLE.store(true, Relaxed);
    let r = f();
    ENABLE.store(false, Relaxed);
    (r, std::array::from_fn(|i| COUNT[i].load(Relaxed)))
}
fn cpu() -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) },
        0
    );
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}
fn pin(id: usize) {
    let mut set: libc::cpu_set_t = unsafe { std::mem::zeroed() };
    unsafe {
        libc::CPU_SET(id, &mut set);
        assert_eq!(
            libc::sched_setaffinity(0, size_of::<libc::cpu_set_t>(), &set),
            0
        );
    }
}
fn memory() -> [u64; 2] {
    let data = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    ["Rss:", "Pss:"].map(|name| {
        data.lines()
            .find_map(|s| s.strip_prefix(name))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap()
    })
}

trait Public: Sync + Sized {
    fn open(keys: usize, shards: usize) -> Self;
    fn put(&self, k: Key, v: Val, d: Option<Instant>);
    fn get<R>(&self, k: &Key, f: impl FnOnce(Option<&Val>) -> R) -> R;
    fn set(&self, k: &Key, d: Option<Instant>) -> bool;
    fn inspect(&self, k: &Key) -> Option<(usize, Option<Instant>)>;
    fn remove(&self, k: Key);
    fn stats(&self) -> Option<[usize; 5]>;
}
impl Public for Store<Key, Val> {
    fn open(keys: usize, shards: usize) -> Self {
        Self::with_shards(keys, shards)
    }
    fn put(&self, k: Key, v: Val, d: Option<Instant>) {
        match d {
            Some(t) => self.insert_until(k, v, t),
            None => self.insert(k, v),
        };
    }
    #[inline]
    fn get<R>(&self, k: &Key, f: impl FnOnce(Option<&Val>) -> R) -> R {
        self.read(k, f)
    }
    #[inline]
    fn set(&self, k: &Key, d: Option<Instant>) -> bool {
        self.set_expiration(k, d)
    }
    fn inspect(&self, k: &Key) -> Option<(usize, Option<Instant>)> {
        self.update(*k, |r| {
            (
                Change::Keep,
                r.map(|e| (e.value.as_ptr() as usize, e.expires_at)),
            )
        })
    }
    fn remove(&self, k: Key) {
        Store::remove(self, &k);
    }
    fn stats(&self) -> Option<[usize; 5]> {
        None
    }
}
impl<D: Deadline<Side: Send + Sync, Field: Send + Sync>> Public for Study<D> {
    fn open(keys: usize, shards: usize) -> Self {
        Self::new(keys, shards)
    }
    fn put(&self, k: Key, v: Val, d: Option<Instant>) {
        self.insert(k, v, d)
    }
    #[inline]
    fn get<R>(&self, k: &Key, f: impl FnOnce(Option<&Val>) -> R) -> R {
        self.read(k, f)
    }
    #[inline]
    fn set(&self, k: &Key, d: Option<Instant>) -> bool {
        self.set_expiration(k, d)
    }
    fn inspect(&self, k: &Key) -> Option<(usize, Option<Instant>)> {
        self.inspect(k)
    }
    fn remove(&self, k: Key) {
        self.remove(k)
    }
    fn stats(&self) -> Option<[usize; 5]> {
        Some(self.geometry())
    }
}

fn forensic<B: Public>(arm: &str, cfg: &Config, d: &Data, deadlines: &[Instant]) {
    packed::roundtrip();
    let (db, init) = meter(|| B::open(cfg.keys, cfg.shards));
    let before = memory();
    let (_, fill) = meter(|| {
        for (i, k) in d.keys.iter().enumerate() {
            db.put(*k, d.value(i, 0).to_vec(), None);
        }
    });
    let filled = memory();
    let (_, first) = meter(|| {
        for (k, t) in d.keys.iter().zip(deadlines) {
            assert!(db.set(k, Some(*t)));
        }
    });
    let all_ttl = memory();
    let (_, renew) = meter(|| {
        for (k, t) in d.keys.iter().zip(deadlines) {
            assert!(db.set(k, Some(*t + Duration::from_nanos(1))));
        }
    });
    let k = d.keys[0];
    let address = db.inspect(&k).unwrap().0;
    let far = Duration::from_secs(1 << 55);
    let future = Instant::now() + far;
    let past = Instant::now() - far;
    let (_, far_first) = meter(|| assert!(db.set(&k, Some(future))));
    assert_eq!(db.inspect(&k), Some((address, Some(future))));
    let far_stats = db.stats();
    let (_, far_renew) = meter(|| assert!(db.set(&k, Some(future + Duration::from_nanos(1)))));
    assert_eq!(
        db.inspect(&k),
        Some((address, Some(future + Duration::from_nanos(1))))
    );
    let (_, past_set) = meter(|| assert!(db.set(&k, Some(past))));
    assert_eq!(db.inspect(&k), None);
    assert!(!db.set(&k, Some(future)));
    db.remove(k);
    let cleaned = db.stats();
    db.put(k, d.value(0, 0).to_vec(), None);
    let (_, far_reuse) = meter(|| assert!(db.set(&k, Some(future))));
    assert_eq!(db.inspect(&k).unwrap().1, Some(future));
    println!(
        "{}",
        json!({"arm":arm,"init":init,"fill":fill,"first":first,"renew":renew,
        "far_first":far_first, "far_renew":far_renew,"past_set":past_set,"far_reuse":far_reuse,
        "before_rss_pss":before,"filled_rss_pss":filled,"all_ttl_rss_pss":all_ttl,"far_geometry":far_stats,
        "removed_geometry":cleaned})
    );
}

fn timing<B: Public, const KIND: u8>(
    arm: &str,
    rep: usize,
    c: &Config,
    d: &Data,
    deadlines: &[Instant],
) {
    let db = B::open(c.keys, c.shards);
    for (i, k) in d.keys.iter().enumerate() {
        db.put(
            *k,
            d.value(i, 0).to_vec(),
            matches!(KIND, 1 | 3).then_some(deadlines[i]),
        );
    }
    const N: usize = 4;
    let per = if KIND < 2 { READS } else { c.keys / N };
    let barrier = Barrier::new(N + 1);
    let (dt, used) = std::thread::scope(|scope| {
        for id in 0..N {
            let db = &db;
            let barrier = &barrier;
            scope.spawn(move || {
                pin(id);
                let mut r = Rng::new(918273 + (rep * N + id) as u64);
                let mut sum = 0u64;
                barrier.wait();
                barrier.wait();
                if KIND < 2 {
                    for _ in 0..per {
                        let i = r.next() as usize % c.keys;
                        let observed = db.get(&d.keys[i], |v| fingerprint(v.unwrap()));
                        assert_eq!(observed, d.fingerprints[i][0]);
                        sum = sum.wrapping_add(observed);
                    }
                } else {
                    for n in 0..per {
                        let i = n * N + id;
                        let t = deadlines[i] + Duration::from_nanos(u64::from(KIND == 3));
                        assert!(db.set(&d.keys[i], Some(t)));
                    }
                }
                black_box(sum);
                barrier.wait();
            });
        }
        barrier.wait();
        let cpu_start = cpu();
        let start = Instant::now();
        barrier.wait();
        barrier.wait();
        (start.elapsed().as_nanos() as u64, cpu() - cpu_start)
    });
    let rss_pss = memory();
    for (i, k) in d.keys.iter().enumerate() {
        let expected =
            (KIND != 0).then(|| deadlines[i] + Duration::from_nanos(u64::from(KIND == 3)));
        assert_eq!(db.inspect(k).unwrap().1, expected);
    }
    println!(
        "{}",
        json!({"arm":arm,"repeat":rep,"work":KIND,"ops":per*N,"wall_ns":dt,"cpu_ns":used,
        "rss_pss":rss_pss,"geometry":db.stats(),"all_deadlines_verified":true})
    );
}
fn drive<B: Public>(
    arm: &str,
    repr: usize,
    mode: &str,
    c: &Config,
    d: &Data,
    deadlines: &[Instant],
) {
    match mode {
        "none" => timing::<B, 0>(arm, repr, c, d, deadlines),
        "all" => timing::<B, 1>(arm, repr, c, d, deadlines),
        "first" => timing::<B, 2>(arm, repr, c, d, deadlines),
        "renew" => timing::<B, 3>(arm, repr, c, d, deadlines),
        "alloc" => forensic::<B>(arm, c, d, deadlines),
        _ => panic!("unknown mode"),
    }
}
fn main() {
    let c = Config::parse().unwrap();
    let d = Data::new(&c);
    let arm = std::env::var("DEADLINE_ARM").unwrap();
    let mode = std::env::var("DEADLINE_WORK").unwrap();
    let rep = std::env::var("DEADLINE_REP")
        .unwrap_or("0".into())
        .parse()
        .unwrap();
    assert!(c.keys.is_multiple_of(4));
    let now = Instant::now() + Duration::from_secs(600);
    let mut r = Rng::new(17091);
    let deadlines = (0..c.keys)
        .map(|_| now + Duration::from_nanos(r.next() % 7_200_000_000_000))
        .collect::<Vec<_>>();
    match arm.as_str() {
        "prod" => drive::<Store<Key, Val>>(&arm, rep, &mode, &c, &d, &deadlines),
        "absolute" => drive::<Study<Absolute>>(&arm, rep, &mode, &c, &d, &deadlines),
        "packed" => drive::<Study<Packed>>(&arm, rep, &mode, &c, &d, &deadlines),
        _ => panic!("unknown arm"),
    }
}
