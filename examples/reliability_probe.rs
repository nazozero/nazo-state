// Fixed-workload derivative of acceptance/closed: separate throughput/latency/
// allocation passes; default secure hashing; process CPU; real final barriers.
// The same file builds against main, this candidate and #69. These two cfgs select
// only public-API adapters and are passed explicitly by the reproduction script.
#![allow(unexpected_cfgs)]
#[cfg(all(feature = "persistence", target_os = "linux"))]
mod probe {
    use nazo_state::{ByteStore, DurableStore};
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::fs;
    use std::path::Path;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::Instant;

    struct Alloc;
    static COUNT: AtomicBool = AtomicBool::new(false);
    static ALLOCS: AtomicU64 = AtomicU64::new(0);
    static BYTES: AtomicU64 = AtomicU64::new(0);
    unsafe impl GlobalAlloc for Alloc {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            if COUNT.load(Ordering::Relaxed) {
                ALLOCS.fetch_add(1, Ordering::Relaxed);
                BYTES.fetch_add(l.size() as u64, Ordering::Relaxed);
            }
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe { System.dealloc(p, l) }
        }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
            if COUNT.load(Ordering::Relaxed) {
                ALLOCS.fetch_add(1, Ordering::Relaxed);
                BYTES.fetch_add(n as u64, Ordering::Relaxed);
            }
            unsafe { System.realloc(p, l, n) }
        }
    }
    #[global_allocator]
    static ALLOCATOR: Alloc = Alloc;

    trait Engine: Sync {
        fn put(&self, k: u64, v: Vec<u8>);
        fn get(&self, k: &u64) -> u64;
        fn copy(&self, k: &u64) -> Vec<u8>;
        fn barrier(&self) {}
        fn checkpoint(&self) {}
    }
    impl Engine for ByteStore {
        fn put(&self, k: u64, v: Vec<u8>) {
            self.insert_bytes(&k.to_le_bytes(), v);
        }
        fn get(&self, k: &u64) -> u64 {
            self.read(&k.to_le_bytes(), |v| v.unwrap()[0] as u64)
        }
        fn copy(&self, k: &u64) -> Vec<u8> {
            self.read(&k.to_le_bytes(), |v| v.unwrap().to_vec())
        }
    }
    #[cfg(not(write_candidate))]
    impl Engine for DurableStore {
        fn put(&self, k: u64, v: Vec<u8>) {
            self.insert(k.to_le_bytes().to_vec(), v).unwrap();
        }
        fn get(&self, k: &u64) -> u64 {
            self.read(&k.to_le_bytes(), |v| v.unwrap()[0] as u64)
                .unwrap()
        }
        fn copy(&self, k: &u64) -> Vec<u8> {
            self.read(&k.to_le_bytes(), |v| v.unwrap().to_vec())
                .unwrap()
        }
        fn checkpoint(&self) {
            self.checkpoint().unwrap();
        }
    }
    #[cfg(write_candidate)]
    impl<const S: bool> Engine for nazo_state::PersistentStore<S> {
        fn put(&self, k: u64, v: Vec<u8>) {
            self.insert(k.to_le_bytes().to_vec(), v).unwrap();
        }
        fn get(&self, k: &u64) -> u64 {
            self.read(&k.to_le_bytes(), |v| v.unwrap()[0] as u64)
                .unwrap()
        }
        fn copy(&self, k: &u64) -> Vec<u8> {
            self.read(&k.to_le_bytes(), |v| v.unwrap().to_vec())
                .unwrap()
        }
        fn barrier(&self) {
            self.durability_barrier().unwrap();
        }
        fn checkpoint(&self) {
            self.checkpoint().unwrap();
        }
    }
    #[cfg(a2)]
    impl Engine for nazo_state::AsyncStore<u64, Vec<u8>> {
        fn put(&self, k: u64, v: Vec<u8>) {
            self.insert(k, v).unwrap().receipt.wait_written().unwrap();
        }
        fn get(&self, k: &u64) -> u64 {
            self.read(&k.to_le_bytes(), |v| v.unwrap()[0] as u64)
                .unwrap()
        }
        fn copy(&self, k: &u64) -> Vec<u8> {
            self.read(&k.to_le_bytes(), |v| v.unwrap().to_vec())
                .unwrap()
        }
        fn barrier(&self) {
            self.barrier().unwrap().wait_durable().unwrap();
        }
        fn checkpoint(&self) {
            panic!("#69 has no online checkpoint");
        }
    }
    #[repr(C)]
    struct Timespec {
        sec: i64,
        ns: i64,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: i32, ts: *mut Timespec) -> i32;
    }
    fn cpu() -> u64 {
        let mut ts = Timespec { sec: 0, ns: 0 };
        assert_eq!(unsafe { clock_gettime(2, &mut ts) }, 0);
        ts.sec as u64 * 1_000_000_000 + ts.ns as u64
    }
    fn memory() -> (u64, u64) {
        let text = fs::read_to_string("/proc/self/smaps_rollup").unwrap();
        let field = |name| {
            text.lines()
                .find_map(|s| {
                    s.strip_prefix(name)
                        .and_then(|v| v.split_whitespace().next()?.parse().ok())
                })
                .unwrap()
        };
        (field("Rss:"), field("Pss:"))
    }
    fn random(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }
    struct Config {
        mode: String,
        work: String,
        pass: String,
        callers: usize,
        bytes: usize,
        ops: usize,
        seed: u64,
        cycles: usize,
        maintain: bool,
    }
    fn run<E: Engine>(
        store: E,
        c: &Config,
        path: &Path,
        reopen: impl FnOnce(Vec<(u64, Vec<u8>)>),
    ) -> String {
        const KEYS: usize = 1024;
        let mut rng = c.seed;
        let keys: Vec<_> = (0..KEYS).map(|_| random(&mut rng)).collect();
        let values: Vec<Vec<u8>> = (0..32)
            .map(|_| (0..c.bytes).map(|_| random(&mut rng) as u8).collect())
            .collect();
        for (i, k) in keys.iter().enumerate() {
            store.put(*k, values[i % 32].clone());
        }
        store.barrier();
        let (rss0, pss0) = memory();
        let cpu0 = cpu();
        let begin = Instant::now();
        COUNT.store(c.pass == "alloc", Ordering::Relaxed);
        let mut all_lat = Vec::new();
        let mut barrier_ns = 0u128;
        let mut checkpoint_ns = 0u128;
        let mut checkpoint_max = 0u128;
        let mut wal_peak = 0;
        for cycle in 0..c.cycles {
            let start = Barrier::new(c.callers);
            let lat = std::thread::scope(|scope| {
                let workers: Vec<_> = (0..c.callers)
                    .map(|caller| {
                        let (keys, values, store, start) = (&keys, &values, &store, &start);
                        scope.spawn(move || {
                            let mut rng = c.seed.wrapping_add(
                                (caller + 1) as u64 * 0x15317 + (cycle as u64) * 7919,
                            );
                            let mut latency = Vec::with_capacity(if c.pass == "latency" {
                                c.ops / c.callers
                            } else {
                                0
                            });
                            start.wait();
                            for i in 0..c.ops / c.callers {
                                // Runtime random lookup through the ordinary API, not prehashing.
                                let k = &keys[random(&mut rng) as usize % KEYS];
                                let write = c.work == "write"
                                    || (c.work == "mixed20" && random(&mut rng).is_multiple_of(5));
                                let at = if c.pass == "latency" {
                                    Some(Instant::now())
                                } else {
                                    None
                                };
                                if write {
                                    store.put(*k, values[(i + caller) % 32].clone());
                                } else {
                                    std::hint::black_box(store.get(k));
                                }
                                if let Some(at) = at {
                                    latency.push(at.elapsed().as_nanos() as u64);
                                }
                            }
                            latency
                        })
                    })
                    .collect();
                workers
                    .into_iter()
                    .map(|w| w.join().unwrap())
                    .collect::<Vec<_>>()
            });
            for row in lat {
                all_lat.extend(row);
            }
            let at = Instant::now();
            store.barrier();
            barrier_ns += at.elapsed().as_nanos();
            wal_peak = wal_peak.max(fs::metadata(path.join("state.wal")).map_or(0, |m| m.len()));
            if c.maintain {
                let at = Instant::now();
                store.checkpoint();
                let ns = at.elapsed().as_nanos();
                checkpoint_ns += ns;
                checkpoint_max = checkpoint_max.max(ns);
            }
        }
        let elapsed = begin.elapsed().as_nanos();
        let cpu_ns = cpu() - cpu0;
        COUNT.store(false, Ordering::Relaxed);
        let allocations = ALLOCS.load(Ordering::Relaxed);
        let allocated_bytes = BYTES.load(Ordering::Relaxed);
        let (rss, pss) = memory();
        let wal = fs::metadata(path.join("state.wal")).map_or(0, |m| m.len());
        use std::os::unix::fs::MetadataExt;
        let disk = fs::metadata(path.join("state.wal")).map_or(0, |m| m.blocks() * 512);
        let expected = keys.iter().map(|k| (*k, store.copy(k))).collect();
        let drop_at = Instant::now();
        drop(store);
        let drop_ns = drop_at.elapsed().as_nanos();
        let at = Instant::now();
        reopen(expected);
        let reopen_ns = at.elapsed().as_nanos();
        all_lat.sort_unstable();
        let q = |n: usize| {
            if all_lat.is_empty() {
                0
            } else {
                all_lat[((all_lat.len() * n).div_ceil(1000) - 1).min(all_lat.len() - 1)]
            }
        };
        format!(
            "{{\"mode\":\"{}\",\"work\":\"{}\",\"pass\":\"{}\",\"callers\":{},\"bytes\":{},\"ops\":{},\"seed\":{},\"cycles\":{},\"maintenance\":{},\"elapsed_ns\":{},\"cpu_ns\":{},\"allocations\":{},\"allocated_bytes\":{},\"rss_kib\":{},\"pss_kib\":{},\"rss_before_kib\":{},\"pss_before_kib\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},\"samples\":{},\"barrier_ns\":{},\"checkpoint_ns\":{},\"checkpoint_max_ns\":{},\"wal_bytes\":{},\"wal_peak_bytes\":{},\"allocated_disk_bytes\":{},\"drop_ns\":{},\"reopen_ns\":{}}}",
            c.mode,
            c.work,
            c.pass,
            c.callers,
            c.bytes,
            c.ops * c.cycles,
            c.seed,
            c.cycles,
            c.maintain,
            elapsed,
            cpu_ns,
            allocations,
            allocated_bytes,
            rss,
            pss,
            rss0,
            pss0,
            q(950),
            q(990),
            q(999),
            all_lat.len(),
            barrier_ns,
            checkpoint_ns,
            checkpoint_max,
            wal,
            wal_peak,
            disk,
            drop_ns,
            reopen_ns
        )
    }
    pub fn main() {
        let args: Vec<_> = std::env::args().collect();
        assert_eq!(
            args.len(),
            11,
            "mode work pass callers bytes ops seed cycles maintenance directory"
        );
        let c = Config {
            mode: args[1].clone(),
            work: args[2].clone(),
            pass: args[3].clone(),
            callers: args[4].parse().unwrap(),
            bytes: args[5].parse().unwrap(),
            ops: args[6].parse().unwrap(),
            seed: args[7].parse().unwrap(),
            cycles: args[8].parse().unwrap(),
            maintain: args[9] == "yes",
        };
        assert!(c.ops.is_multiple_of(c.callers));
        let path = Path::new(&args[10]);
        assert!(!path.exists(), "fresh directory required");
        let output = match c.mode.as_str() {
            "memory" => run(ByteStore::new(256), &c, path, |_| {}),
            "sync" => run(DurableStore::open(path).unwrap(), &c, path, |expected| {
                let s = DurableStore::open(path).unwrap();
                assert_eq!(s.resident_len().unwrap(), 1024);
                for (k, v) in expected {
                    assert_eq!(
                        s.read(&k.to_le_bytes(), |got| got.map(<[u8]>::to_vec))
                            .unwrap(),
                        Some(v)
                    );
                }
            }),
            #[cfg(write_candidate)]
            "write" => run(
                nazo_state::WriteStore::open(path).unwrap(),
                &c,
                path,
                |expected| {
                    let s = nazo_state::WriteStore::open(path).unwrap();
                    assert_eq!(s.resident_len().unwrap(), 1024);
                    for (k, v) in expected {
                        assert_eq!(
                            s.read(&k.to_le_bytes(), |got| got.map(<[u8]>::to_vec))
                                .unwrap(),
                            Some(v)
                        );
                    }
                },
            ),
            #[cfg(a2)]
            "a2" => run(
                nazo_state::AsyncStore::open(
                    path,
                    nazo_state::AsyncOptions {
                        sync_policy: nazo_state::AsyncSyncPolicy::OnBarrier,
                        ..Default::default()
                    },
                )
                .unwrap(),
                &c,
                path,
                |expected| {
                    let s = DurableStore::open(path).unwrap();
                    for (k, v) in expected {
                        assert_eq!(
                            s.read(&k.to_le_bytes(), |got| got.map(<[u8]>::to_vec))
                                .unwrap(),
                            Some(v)
                        );
                    }
                },
            ),
            _ => panic!("mode not built"),
        };
        println!("{output}");
    }
}
#[cfg(all(feature = "persistence", target_os = "linux"))]
fn main() {
    probe::main();
}
#[cfg(not(all(feature = "persistence", target_os = "linux")))]
fn main() {}
