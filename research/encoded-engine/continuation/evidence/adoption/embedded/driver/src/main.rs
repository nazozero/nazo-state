use kevy_embedded::{AppendFsync, Config, Store as Kevy};
use nazo_state::{ByteStore, Change, EntryRef, PersistentStore};
use std::hint::black_box;
use std::path::Path;
use std::sync::Barrier;
use std::thread;
use std::time::Instant;

trait Engine: Sync {
    fn borrow(&self, k: &[u8]) -> u8;
    fn owned(&self, k: &[u8]) -> Vec<u8>;
    fn put(&self, k: &[u8], v: &[u8]);
    fn take(&self, k: &[u8]) -> Vec<u8>;
    fn incr(&self, k: &[u8]) -> i64;
    fn fence(&self);
}
fn view(v: Option<&[u8]>) -> u8 {
    let v = v.unwrap();
    v[0] ^ v[v.len() - 1]
}
fn add(e: Option<EntryRef<'_, [u8]>>) -> (Change<Vec<u8>>, i64) {
    let e = e.unwrap();
    let n = std::str::from_utf8(e.value)
        .unwrap()
        .parse::<i64>()
        .unwrap()
        .checked_add(1)
        .unwrap();
    (
        Change::Put {
            value: n.to_string().into_bytes(),
            expires_at: e.expires_at,
        },
        n,
    )
}
impl Engine for ByteStore {
    fn borrow(&self, k: &[u8]) -> u8 {
        self.read(k, view)
    }
    fn owned(&self, k: &[u8]) -> Vec<u8> {
        self.get_owned(k).unwrap()
    }
    fn put(&self, k: &[u8], v: &[u8]) {
        self.set(k, v)
    }
    fn take(&self, k: &[u8]) -> Vec<u8> {
        self.take(k).unwrap()
    }
    fn incr(&self, k: &[u8]) -> i64 {
        self.update(k, add).unwrap()
    }
    fn fence(&self) {}
}
impl<const S: bool> Engine for PersistentStore<S> {
    fn borrow(&self, k: &[u8]) -> u8 {
        self.read(k, view).unwrap()
    }
    fn owned(&self, k: &[u8]) -> Vec<u8> {
        self.read(k, |v| v.unwrap().to_vec()).unwrap()
    }
    fn put(&self, k: &[u8], v: &[u8]) {
        self.put(k, v, None).unwrap()
    }
    fn take(&self, k: &[u8]) -> Vec<u8> {
        self.remove(k).unwrap().unwrap()
    }
    fn incr(&self, k: &[u8]) -> i64 {
        self.update(k, add).unwrap()
    }
    fn fence(&self) {
        self.durability_barrier().unwrap();
    }
}
impl Engine for Kevy {
    fn borrow(&self, k: &[u8]) -> u8 {
        self.get_with(k, view).unwrap()
    }
    fn owned(&self, k: &[u8]) -> Vec<u8> {
        self.get(k).unwrap().unwrap()
    }
    fn put(&self, k: &[u8], v: &[u8]) {
        assert!(self.set(k, v).unwrap());
    }
    fn take(&self, k: &[u8]) -> Vec<u8> {
        self.getdel(k).unwrap().unwrap()
    }
    fn incr(&self, k: &[u8]) -> i64 {
        self.incr_by(k, 1).unwrap()
    }
    fn fence(&self) {
        self.fsync_aof().unwrap();
    }
}
fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
#[derive(Clone, Copy, PartialEq)]
enum Work {
    Borrow,
    Owned,
    Set,
    Mixed,
    Cycle,
    Incr,
}
struct Case {
    engine: String,
    mode: String,
    work: String,
    width: usize,
    threads: usize,
    n: usize,
    size: usize,
    seed: u64,
    path: String,
}
fn work(name: &str) -> Work {
    match name {
        "borrow" => Work::Borrow,
        "owned" => Work::Owned,
        "set" => Work::Set,
        "mix80" => Work::Mixed,
        "take-put" => Work::Cycle,
        "atomic-incr" => Work::Incr,
        _ => panic!(),
    }
}
fn key(id: usize, seed: u64) -> [u8; 16] {
    let mut k = [0; 16];
    k[..8].copy_from_slice(&mix(id as u64 ^ seed).to_le_bytes());
    k[8..].copy_from_slice(&(id as u64).to_le_bytes());
    k
}
fn cpu() -> u64 {
    let mut v = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    unsafe {
        assert_eq!(
            libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut v),
            0
        );
    }
    v.tv_sec as u64 * 1_000_000_000 + v.tv_nsec as u64
}
fn memory() -> (usize, usize) {
    let m = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let kb = |k: &str| {
        m.lines()
            .find(|x| x.starts_with(k))
            .unwrap()
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap()
    };
    (kb("Pss:"), kb("Rss:"))
}
fn run<D: Engine>(c: &Case, open: impl Fn() -> D) {
    let w = work(&c.work);
    let db = open();
    let persist = c.mode != "memory";
    let keys: Vec<_> = (0..c.size).map(|i| key(i, c.seed)).collect();
    let pool: Vec<Vec<u8>> = (0..256)
        .map(|v| {
            (0..c.width)
                .map(|j| mix(c.seed ^ (v * c.width + j) as u64) as u8)
                .collect()
        })
        .collect();
    for (i, k) in keys.iter().enumerate() {
        db.put(
            k,
            if w == Work::Incr {
                b"0"
            } else {
                &pool[i % 256]
            },
        );
    }
    if persist {
        db.fence();
    }
    for k in &keys {
        black_box(db.borrow(k));
    }
    let per = c.n / c.threads;
    assert_eq!(c.n, per * c.threads);
    let route = |t: usize, j: usize| {
        let u = mix((t * per + j) as u64 ^ c.seed);
        let slice = c.size / c.threads;
        let id = if w == Work::Incr {
            u as usize % c.size
        } else {
            t * slice + u as usize % slice
        };
        (
            id,
            (u >> 32) as usize % 256,
            w == Work::Set || w == Work::Cycle || w == Work::Mixed && (u >> 40) % 5 == 0,
        )
    };
    let interval = if persist { 1 } else { 32 };
    let ready = Barrier::new(c.threads + 1);
    let go = Barrier::new(c.threads + 1);
    let done = Barrier::new(c.threads + 1);
    let (wall, cost, ack_ns, mut lat) = thread::scope(|s| {
        let mut jobs = Vec::new();
        for t in 0..c.threads {
            let (db, keys, pool, ready, go, done, route) =
                (&db, &keys, &pool, &ready, &go, &done, &route);
            jobs.push(s.spawn(move || {
                let mut l = Vec::with_capacity(per.div_ceil(interval));
                ready.wait();
                go.wait();
                for j in 0..per {
                    let (id, tag, put) = route(t, j);
                    let k = &keys[id];
                    let v = &pool[tag];
                    let now = (j % interval == 0).then(Instant::now);
                    match w {
                        Work::Borrow => {
                            black_box(db.borrow(k));
                        }
                        Work::Owned => {
                            black_box(db.owned(k));
                        }
                        Work::Set => db.put(k, v),
                        Work::Mixed if put => db.put(k, v),
                        Work::Mixed => {
                            black_box(db.owned(k));
                        }
                        Work::Cycle => {
                            black_box(db.take(k));
                            db.put(k, v);
                        }
                        Work::Incr => {
                            black_box(db.incr(k));
                        }
                    }
                    if let Some(now) = now {
                        l.push(now.elapsed().as_nanos() as u64);
                    }
                }
                done.wait();
                l
            }));
        }
        ready.wait();
        let start_cpu = cpu();
        let start = Instant::now();
        go.wait();
        done.wait();
        let ack_ns = start.elapsed().as_nanos() as u64;
        if c.mode == "write" {
            db.fence();
        }
        let wall = start.elapsed().as_nanos() as u64;
        let cost = cpu() - start_cpu;
        let l = jobs
            .into_iter()
            .flat_map(|j| j.join().unwrap())
            .collect::<Vec<_>>();
        (wall, cost, ack_ns, l)
    });
    let (pss, rss) = memory();
    lat.sort_unstable();
    let (db, reopen) = if persist {
        drop(db);
        let t = Instant::now();
        let db = open();
        (db, Some(t.elapsed().as_secs_f64() * 1000.))
    } else {
        (db, None)
    };
    let mut expected: Vec<_> = (0..c.size)
        .map(|i| if w == Work::Incr { 0 } else { i % 256 })
        .collect();
    for t in 0..c.threads {
        for j in 0..per {
            let (id, tag, put) = route(t, j);
            if w == Work::Incr {
                expected[id] += 1;
            } else if put {
                expected[id] = tag;
            }
        }
    }
    for (i, k) in keys.iter().enumerate() {
        let got = db.owned(k);
        if w == Work::Incr {
            assert_eq!(got, expected[i].to_string().into_bytes());
        } else {
            assert_eq!(&got, &pool[expected[i]]);
        }
    }
    let p = |n: usize| lat[(lat.len() * n).div_ceil(1000) - 1] as f64 / 1000.;
    println!(
        "{}",
        serde_json::json!({"engine":c.engine,"mode":c.mode,"work":c.work,"bytes":c.width,"callers":c.threads,"ops":c.n,"rows":c.size,"seed":c.seed,"samples":lat.len(),"wall_ns":wall,"ack_ns":ack_ns,"cpu_ns":cost,"qps":c.n as f64*1e9/wall as f64,"cpu_ns_op":cost as f64/c.n as f64,"p50_us":p(500),"p95_us":p(950),"p99_us":p(990),"p999_us":p(999),"pss_kib":pss,"rss_kib":rss,"reopen_ms":reopen,"verified_rows":keys.len()})
    );
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    let n = |i: usize| a[i].parse::<usize>().unwrap();
    let c = Case {
        engine: a[1].clone(),
        mode: a[2].clone(),
        work: a[3].clone(),
        width: n(4),
        threads: n(5),
        n: n(6),
        size: n(7),
        seed: a[8].parse().unwrap(),
        path: a[9].clone(),
    };
    match (c.engine.as_str(), c.mode.as_str()) {
        ("nazo", "memory") => run(&c, || ByteStore::new(64)),
        ("nazo", "write") => run(&c, || {
            PersistentStore::<false>::open_with_shards(Path::new(&c.path), 64).unwrap()
        }),
        ("nazo", "sync") => run(&c, || {
            PersistentStore::<true>::open_with_shards(Path::new(&c.path), 64).unwrap()
        }),
        ("kevy", mode) => run(&c, || {
            let mut cfg = Config::default().with_shards(64).with_ttl_reaper_manual();
            if mode != "memory" {
                cfg = cfg
                    .with_persist(&c.path)
                    .with_appendfsync(if mode == "sync" {
                        AppendFsync::Always
                    } else {
                        AppendFsync::No
                    });
            }
            Kevy::open(cfg).unwrap()
        }),
        _ => panic!(),
    }
}
