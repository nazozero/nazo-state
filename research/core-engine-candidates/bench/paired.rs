//! Linux process-per-workload study of borrowed and transferred byte operations.
#[cfg(feature = "baseline")]
#[path = "main_adapter.rs"]
mod adapter;
#[cfg(not(feature = "baseline"))]
#[path = "candidate_adapter.rs"]
mod adapter;

use adapter::{Disk, Memory};
use std::fs;
use std::hint::black_box;
use std::path::Path;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Instant;

fn decode(bytes: Option<&[u8]>) -> u64 {
    bytes
        .map(|b| u64::from_le_bytes(b[..8].try_into().unwrap()))
        .unwrap_or(0)
}
fn next(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}
fn cpu_ns() -> u64 {
    #[repr(C)]
    struct Time {
        sec: std::os::raw::c_long,
        ns: std::os::raw::c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: std::os::raw::c_int, out: *mut Time) -> std::os::raw::c_int;
    }
    let mut t = Time { sec: 0, ns: 0 };
    // Linux CLOCK_PROCESS_CPUTIME_ID sums user and kernel CPU for every thread.
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    t.sec as u64 * 1_000_000_000 + t.ns as u64
}
fn pss_kib() -> u64 {
    fs::read_to_string("/proc/self/smaps_rollup")
        .unwrap()
        .lines()
        .find_map(|line| {
            line.strip_prefix("Pss:")?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
        .unwrap()
}
#[derive(Default)]
struct Stats {
    operations: usize,
    wall: u64,
    cpu: u64,
    latency: Vec<u64>,
}
impl Stats {
    fn report(&mut self, name: &str, pss: u64) {
        self.latency.sort_unstable();
        let q = |p: usize| {
            if self.latency.is_empty() {
                0
            } else {
                self.latency[(p * self.latency.len()).div_ceil(100) - 1]
            }
        };
        println!(
            "{name},{},{},{},{},{},{},{},{}",
            self.operations,
            self.wall,
            self.cpu,
            self.latency.len(),
            q(50),
            q(99),
            q(100),
            pss
        );
    }
    fn run(&mut self, n: usize, stride: usize, mut op: impl FnMut(usize)) {
        self.latency.reserve(n.div_ceil(stride));
        let cpu = cpu_ns();
        let start = Instant::now();
        for i in 0..n {
            if i % stride == 0 {
                let t = Instant::now();
                op(i);
                self.latency.push(t.elapsed().as_nanos() as u64);
            } else {
                op(i);
            }
        }
        self.wall += start.elapsed().as_nanos() as u64;
        self.cpu += cpu_ns() - cpu;
        self.operations += n;
    }
}
fn million() {
    let db = Memory::new();
    let n = 1usize << 20;
    let mut load = Stats::default();
    load.run(n, 256, |i| {
        db.put(&(i as u64).to_le_bytes(), &(i as u64 + 1).to_le_bytes())
    });
    let pss = pss_kib();
    load.report("million-insert", pss);
    let mut state = 0xa90d12u64;
    let mut hit = Stats::default();
    hit.run(2 * n, 64, |_| {
        let k = next(&mut state) & (n - 1) as u64;
        assert_eq!(black_box(db.read(&k.to_le_bytes())), k + 1);
    });
    hit.report("million-read", pss);
    let mut mixed = Stats::default();
    mixed.run(n, 64, |i| {
        let k = next(&mut state) & (n - 1) as u64;
        if i % 5 == 0 {
            db.put(&k.to_le_bytes(), &(i as u64 + 1).to_le_bytes());
        } else {
            assert_ne!(black_box(db.read(&k.to_le_bytes())), 0);
        }
    });
    mixed.report("million-mixed80", pss_kib());
}

fn varied() {
    const N: usize = 262_144;
    const KEY_LENS: [usize; 8] = [5, 8, 14, 20, 31, 47, 72, 128];
    const VALUE_LENS: [usize; 11] = [8, 15, 21, 22, 31, 47, 64, 128, 256, 512, 768];
    fn value(tag: u64, scratch: &mut [u8; 768]) -> &[u8] {
        scratch[..8].copy_from_slice(&tag.to_le_bytes());
        let kind = (tag.wrapping_mul(0x9e3779b97f4a7c15) >> 32) as usize % VALUE_LENS.len();
        &scratch[..VALUE_LENS[kind]]
    }
    // Own the same packed corpus outside either engine. Queries borrow slices
    // from it; generating random strings or allocating keys is outside timing.
    let mut fixture = Stats::default();
    let mut bytes = Vec::with_capacity(N / KEY_LENS.len() * KEY_LENS.iter().sum::<usize>());
    let mut offsets = Vec::with_capacity(N + 1);
    let mut expected = Vec::with_capacity(N);
    let mut key_rng = 0x84ab1f2u64;
    fixture.run(1, 1, |_| {
        for i in 0..N {
            offsets.push(bytes.len() as u32);
            bytes.extend_from_slice(&(i as u32).to_le_bytes());
            for _ in 4..KEY_LENS[i % KEY_LENS.len()] {
                bytes.push((next(&mut key_rng) >> 56) as u8);
            }
            expected.push(i as u64 + 1);
        }
        offsets.push(bytes.len() as u32);
    });
    fixture.report("varied-fixture-build", pss_kib());
    let key = |i: usize| &bytes[offsets[i] as usize..offsets[i + 1] as usize];
    let db = Memory::new();
    let mut scratch = std::array::from_fn(|i| (i as u8).wrapping_mul(37));
    let mut load = Stats::default();
    load.run(N, 128, |i| db.put(key(i), value(expected[i], &mut scratch)));
    load.report("varied-insert", pss_kib());
    let mut rng = 0x248f15e8u64;
    let mut get = Stats::default();
    get.run(4 * N, 64, |_| {
        let i = next(&mut rng) as usize & (N - 1);
        assert_eq!(black_box(db.read(key(i))), expected[i]);
    });
    get.report("varied-read", pss_kib());
    let mut mix = Stats::default();
    mix.run(2 * N, 64, |step| {
        let i = next(&mut rng) as usize & (N - 1);
        if step % 5 == 0 {
            expected[i] = (N + step + 1) as u64;
            db.put(key(i), value(expected[i], &mut scratch));
        } else {
            assert_eq!(black_box(db.read(key(i))), expected[i]);
        }
    });
    mix.report("varied-mixed80", pss_kib());
    // After taking every timing and PSS measurement, verify full byte equality
    // for all keys including rows whose last replacement changed payload size.
    for (i, tag) in expected.into_iter().enumerate() {
        assert_eq!(db.take(key(i)), value(tag, &mut scratch));
    }
}

fn contention(hot: bool) {
    let db = Arc::new(Memory::new());
    const THREADS: usize = 4;
    const OPS: usize = 100_000;
    let ready = Arc::new(Barrier::new(THREADS + 1));
    let go = Arc::new(Barrier::new(THREADS + 1));
    let workers: Vec<_> = (0..THREADS)
        .map(|id| {
            let (db, ready, go) = (db.clone(), ready.clone(), go.clone());
            thread::spawn(move || {
                let key = (if hot { 0 } else { id } as u64).to_le_bytes();
                let mut samples = Vec::with_capacity(OPS.div_ceil(64));
                ready.wait();
                go.wait();
                for i in 0..OPS {
                    let ts = (i % 64 == 0).then(Instant::now);
                    db.increment(&key);
                    if let Some(ts) = ts {
                        samples.push(ts.elapsed().as_nanos() as u64);
                    }
                }
                samples
            })
        })
        .collect();
    ready.wait();
    let t = Instant::now();
    let cpu = cpu_ns();
    go.wait();
    let mut latency = Vec::new();
    for w in workers {
        latency.extend(w.join().unwrap());
    }
    let wall = t.elapsed().as_nanos() as u64;
    let cpu = cpu_ns() - cpu;
    let mut result = Stats {
        operations: OPS * THREADS,
        wall,
        cpu,
        latency,
    };
    assert_eq!(
        (0..THREADS)
            .map(|i| db.read(&(i as u64).to_le_bytes()))
            .sum::<u64>(),
        (OPS * THREADS) as u64
    );
    result.report(
        if hot {
            "update-hot4"
        } else {
            "update-private4"
        },
        pss_kib(),
    );
}
fn transaction<const FIXED: bool>() {
    let db = Memory::new();
    let mut state = 0x20cca1u64;
    const N: u64 = 4096;
    for k in 0..N {
        db.put(&k.to_le_bytes(), &50_000u64.to_le_bytes());
    }
    let mut s = Stats::default();
    s.run(500_000, 64, |_| {
        let a = next(&mut state) & (N - 1);
        let b = (a + 1 + next(&mut state) % (N - 1)) & (N - 1);
        let (ka, kb) = (a.to_le_bytes(), b.to_le_bytes());
        if FIXED {
            db.transfer_fixed([&ka, &kb]);
        } else {
            db.transfer([&ka, &kb]);
        }
    });
    assert_eq!(
        (0..N).map(|k| db.read(&k.to_le_bytes())).sum::<u64>(),
        N * 50_000
    );
    s.report(
        if FIXED {
            "transaction-2-fixed"
        } else {
            "transaction-2"
        },
        pss_kib(),
    );
}
fn nx() {
    let db = Memory::new();
    let mut s = Stats::default();
    // Alternating fresh key and immediate failed NX, caller-owned 24 byte values.
    s.run(262_144, 127, |i| {
        let k = (i as u64 / 2).to_le_bytes();
        assert_eq!(db.nx(&k, vec![(i % 255) as u8; 24]), i % 2 == 0);
    });
    s.report("nx-half-hit", pss_kib());
}
fn large() {
    let db = Memory::new();
    let mut create = Stats::default();
    let mut take = Stats::default();
    let mut pss = 0;
    for wave in 0..16 {
        create.run(64, 1, |i| {
            db.put_owned(&(i as u64).to_le_bytes(), vec![1 + wave; 512 * 1024])
        });
        pss = pss.max(pss_kib());
        take.run(64, 1, |i| {
            let value = db.take(&(i as u64).to_le_bytes());
            assert_eq!(value.len(), 512 * 1024);
            assert_eq!(value[0], 1 + wave);
            black_box(&value);
            drop(value);
        });
    }
    let mut cycle = Stats {
        operations: take.operations,
        wall: take.wall + create.wall,
        cpu: take.cpu + create.cpu,
        latency: Vec::new(),
    };
    take.report("getdel-512k-drop", pss);
    create.report("create-put-512k", pss);
    cycle.report("create-take-drop-512k-cycle", pss);
}
fn durable<const SYNC: bool>(dir: &Path) {
    let db = Disk::<SYNC>::open(dir).unwrap();
    let n = if SYNC { 512 } else { 32_768 };
    let mut s = Stats::default();
    s.run(n, 1, |i| {
        db.put(
            &((i % 256) as u64).to_le_bytes(),
            &(i as u64 + 1).to_le_bytes(),
        )
    });
    s.report(if SYNC { "sync-put" } else { "write-put" }, pss_kib());
    drop(db);
    let mut open = Stats::default();
    let mut out = None;
    open.run(1, 1, |_| out = Some(Disk::<SYNC>::open(dir).unwrap()));
    let db = out.unwrap();
    for i in 0..256 {
        assert_eq!(db.read(&(i as u64).to_le_bytes()), (n - 256 + i + 1) as u64);
    }
    open.report(if SYNC { "sync-reopen" } else { "write-reopen" }, pss_kib());
}
fn ttl(dir: &Path) {
    let db = Disk::<false>::open(dir).unwrap();
    db.put(b"large", &vec![7; 512 * 1024]);
    let future = db.deadline();
    let mut s = Stats::default();
    s.run(4096, 1, |i| {
        db.expire(b"large", if i % 2 == 0 { Some(future) } else { None })
    });
    s.report("write-large-ttl-toggle", pss_kib());
    drop(db);
    assert_eq!(
        Disk::<false>::open(dir).unwrap().read(b"large"),
        u64::from_le_bytes([7; 8])
    );
}
fn checkpoint(dir: &Path, larger: bool) {
    let keys = if larger { 65_536u64 } else { 8192 };
    let width = if larger { 512 } else { 128 };
    const WRITES: usize = 1024;
    let db = Disk::<false>::open(dir).unwrap();
    let initial = vec![9u8; width];
    for i in 0..keys {
        db.put(&i.to_le_bytes(), &initial);
    }
    let (mut cp, mut fg, mut full) = (Stats::default(), Stats::default(), Stats::default());
    let mut overlap = 0usize;
    for wave in 0..6u64 {
        db.put(b"dirty", &wave.to_le_bytes());
        let gate = Barrier::new(2);
        let outer = Instant::now();
        let cpu = cpu_ns();
        let (cut, writer) = thread::scope(|scope| {
            let worker = scope.spawn(|| {
                let mut times = Vec::with_capacity(WRITES);
                gate.wait();
                let start = Instant::now();
                for j in 0..WRITES as u64 {
                    let begin = Instant::now();
                    db.put(
                        &(keys + j).to_le_bytes(),
                        &(wave * WRITES as u64 + j).to_le_bytes(),
                    );
                    times.push((begin, Instant::now()));
                }
                (start, Instant::now(), times)
            });
            gate.wait();
            let a = Instant::now();
            db.checkpoint();
            let b = Instant::now();
            ((a, b), worker.join().unwrap())
        });
        let elapsed = outer.elapsed().as_nanos() as u64;
        full.cpu += cpu_ns() - cpu;
        full.wall += elapsed;
        full.operations += 1;
        full.latency.push(elapsed);
        let span = cut.1.duration_since(cut.0).as_nanos() as u64;
        cp.wall += span;
        cp.operations += 1;
        cp.latency.push(span);
        fg.wall += writer.1.duration_since(writer.0).as_nanos() as u64;
        fg.operations += WRITES;
        for (a, b) in writer.2 {
            overlap += usize::from(a >= cut.0 && b <= cut.1);
            fg.latency.push(b.duration_since(a).as_nanos() as u64);
        }
    }
    let pss = pss_kib();
    full.report(
        if larger {
            "checkpoint32m-and-1024-writes"
        } else {
            "checkpoint-and-1024-writes"
        },
        pss,
    );
    cp.report(
        if larger {
            "checkpoint32m-only-wall"
        } else {
            "checkpoint-only-wall"
        },
        pss,
    );
    fg.report(
        if larger {
            "checkpoint32m-foreground-write"
        } else {
            "checkpoint-foreground-write"
        },
        pss,
    );
    eprintln!("overlap={overlap}");
    drop(db);
    let reopened = Disk::<false>::open(dir).unwrap();
    for i in 0..keys {
        assert_eq!(reopened.read(&i.to_le_bytes()), decode(Some(&initial)));
    }
    for j in 0..WRITES as u64 {
        assert_eq!(
            reopened.read(&(keys + j).to_le_bytes()),
            5 * WRITES as u64 + j
        );
    }
}
mod offered;

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let dir = Path::new(&args[2]);
    match args[1].as_str() {
        "million" => million(),
        "varied" => varied(),
        "offered500" => offered::run(500_000),
        "offered2000" => offered::run(2_000_000),
        "hot" => contention(true),
        "private" => contention(false),
        "transaction" => transaction::<false>(),
        "transaction-fixed" => transaction::<true>(),
        "nx" => nx(),
        "large" => large(),
        "write" => durable::<false>(dir),
        "sync" => durable::<true>(dir),
        "checkpoint" => checkpoint(dir, false),
        "checkpoint32m" => checkpoint(dir, true),
        "ttl" => ttl(dir),
        _ => panic!("unknown workload"),
    }
}
