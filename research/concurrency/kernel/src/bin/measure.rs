//! Closed-loop mechanism experiment with equal fixed-cell operations.
//! Run each configuration in a fresh process; report sampled latency honestly.
use nazo_concurrency_kernel::{AtomicCells, LockedCells, SplitCells};
use nazo_state::{Change, Store};
use parking_lot::{Mutex, RwLock};
use std::hint::black_box;
use std::sync::{Barrier, OnceLock};
use std::time::{Duration, Instant};

const PAIRS: usize = 2048;

// Workload-specialized controls: one lock for the complete fixed pair.
// 128 bytes/pair matches two 64-byte cells; no compact-layout advantage.
// These controls do not implement arbitrary overlapping index transactions.
#[repr(align(128))]
struct PairLine<T>(T);
struct PairRw(Box<[PairLine<RwLock<[u32; 2]>>]>);
struct PairMutex(Box<[PairLine<Mutex<[u32; 2]>>]>);

trait Backend: Sync {
    fn read(&self, key: usize) -> u32;
    fn pair(&self, pair: usize) -> [u32; 2];
    fn increment(&self, pair: usize);
    fn total(&self) -> u64 {
        (0..PAIRS * 2).map(|key| u64::from(self.read(key))).sum()
    }
}

impl Backend for PairRw {
    fn read(&self, key: usize) -> u32 {
        self.0[key / 2].0.read()[key % 2]
    }
    fn pair(&self, pair: usize) -> [u32; 2] {
        *self.0[pair].0.read()
    }
    fn increment(&self, pair: usize) {
        let mut value = self.0[pair].0.write();
        assert_eq!(value[0], value[1]);
        let next = value[0].checked_add(1).unwrap();
        *value = [next; 2];
    }
}

impl Backend for PairMutex {
    fn read(&self, key: usize) -> u32 {
        self.0[key / 2].0.lock()[key % 2]
    }
    fn pair(&self, pair: usize) -> [u32; 2] {
        *self.0[pair].0.lock()
    }
    fn increment(&self, pair: usize) {
        let mut value = self.0[pair].0.lock();
        assert_eq!(value[0], value[1]);
        let next = value[0].checked_add(1).unwrap();
        *value = [next; 2];
    }
}

impl<const SC: bool> Backend for AtomicCells<SC> {
    fn read(&self, key: usize) -> u32 {
        self.read(key)
    }
    fn pair(&self, pair: usize) -> [u32; 2] {
        self.snapshot([pair * 2, pair * 2 + 1])
    }
    fn increment(&self, pair: usize) {
        self.transaction([pair * 2, pair * 2 + 1], |[a, b]| {
            assert_eq!(a, b);
            ([a.checked_add(1).unwrap(), b.checked_add(1).unwrap()], ())
        })
        .unwrap();
    }
}

impl Backend for LockedCells {
    fn read(&self, key: usize) -> u32 {
        self.read(key)
    }
    fn pair(&self, pair: usize) -> [u32; 2] {
        self.snapshot([pair * 2, pair * 2 + 1])
    }
    fn increment(&self, pair: usize) {
        self.transaction([pair * 2, pair * 2 + 1], |[a, b]| {
            assert_eq!(a, b);
            ([a.checked_add(1).unwrap(), b.checked_add(1).unwrap()], ())
        })
        .unwrap();
    }
}

impl Backend for SplitCells {
    fn read(&self, key: usize) -> u32 {
        self.read(key)
    }
    fn pair(&self, pair: usize) -> [u32; 2] {
        self.snapshot([pair * 2, pair * 2 + 1])
    }
    fn increment(&self, pair: usize) {
        self.transaction([pair * 2, pair * 2 + 1], |[a, b]| {
            assert_eq!(a, b);
            ([a.checked_add(1).unwrap(), b.checked_add(1).unwrap()], ())
        })
        .unwrap();
    }
}

impl Backend for Store<usize, u32> {
    fn read(&self, key: usize) -> u32 {
        self.read(&key, |value| *value.unwrap())
    }
    fn pair(&self, pair: usize) -> [u32; 2] {
        self.transaction([pair * 2, pair * 2 + 1], |entries| {
            (
                [Change::Keep, Change::Keep],
                entries.map(|e| *e.unwrap().value),
            )
        })
        .unwrap()
    }
    fn increment(&self, pair: usize) {
        self.transaction([pair * 2, pair * 2 + 1], |entries| {
            let [a, b] = entries.map(|e| *e.unwrap().value);
            assert_eq!(a, b);
            (
                [a.checked_add(1).unwrap(), b.checked_add(1).unwrap()].map(Change::set),
                (),
            )
        })
        .unwrap();
    }
}

#[derive(Clone, Copy)]
enum Footprint {
    Hot,
    Uniform,
    Disjoint,
}

#[derive(Clone, Copy)]
struct Scenario {
    footprint: Footprint,
    write_percent: u64,
    point: bool,
}

fn scenario(name: &str) -> Scenario {
    match name {
        "point-hot-read" => Scenario {
            footprint: Footprint::Hot,
            write_percent: 0,
            point: true,
        },
        "pair-hot-read" => Scenario {
            footprint: Footprint::Hot,
            write_percent: 0,
            point: false,
        },
        "pair-uniform-read" => Scenario {
            footprint: Footprint::Uniform,
            write_percent: 0,
            point: false,
        },
        "pair-hot-95r" => Scenario {
            footprint: Footprint::Hot,
            write_percent: 5,
            point: false,
        },
        "pair-hot-50r" => Scenario {
            footprint: Footprint::Hot,
            write_percent: 50,
            point: false,
        },
        "pair-hot-write" => Scenario {
            footprint: Footprint::Hot,
            write_percent: 100,
            point: false,
        },
        "pair-disjoint-95r" => Scenario {
            footprint: Footprint::Disjoint,
            write_percent: 5,
            point: false,
        },
        "pair-disjoint-write" => Scenario {
            footprint: Footprint::Disjoint,
            write_percent: 100,
            point: false,
        },
        _ => panic!("unknown scenario: {name}"),
    }
}

struct Counts {
    operations: u64,
    writes: u64,
    nanos: Vec<(u64, bool)>,
    elapsed: Duration,
}

fn workload<B: Backend>(
    backend: &B,
    scenario: Scenario,
    worker: usize,
    duration: Duration,
    sample: bool,
    seed: &mut u64,
    common_start: Option<Instant>,
) -> Counts {
    let mut result = Counts {
        operations: 0,
        writes: 0,
        nanos: if sample {
            Vec::with_capacity(32768)
        } else {
            Vec::new()
        },
        elapsed: Duration::ZERO,
    };
    let start = common_start.unwrap_or_else(Instant::now);
    loop {
        for _ in 0..256 {
            *seed ^= *seed << 13;
            *seed ^= *seed >> 7;
            *seed ^= *seed << 17;
            let pair = match scenario.footprint {
                Footprint::Hot => 0,
                Footprint::Uniform => (*seed as usize >> 16) % PAIRS,
                Footprint::Disjoint => worker,
            };
            let write = *seed % 100 < scenario.write_percent;
            // Stagger sampling by worker so measurement writes do not synchronize.
            let sampled = sample && (result.operations + worker as u64 * 73) & 1023 == 0;
            let before = sampled.then(Instant::now);
            if write {
                backend.increment(pair);
                result.writes += 1;
            } else if scenario.point {
                black_box(backend.read(pair * 2));
            } else {
                let values = backend.pair(pair);
                assert_eq!(values[0], values[1], "fractured transaction snapshot");
                black_box(values);
            }
            if let Some(before) = before {
                result
                    .nanos
                    .push((before.elapsed().as_nanos() as u64, write));
            }
            result.operations += 1;
        }
        if start.elapsed() >= duration {
            result.elapsed = start.elapsed();
            return result;
        }
    }
}

fn run<B: Backend>(
    backend: B,
    backend_name: &str,
    name: &str,
    threads: usize,
    millis: u64,
    seed: u64,
) {
    assert!((1..=PAIRS).contains(&threads));
    let scenario = scenario(name);
    let ready = Barrier::new(threads + 1);
    let start = Barrier::new(threads + 1);
    let measured_start = OnceLock::new();
    let seed_for_run = seed;
    let (mut rows, warm_writes) = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|worker| {
                let backend = &backend;
                let ready = &ready;
                let start = &start;
                let measured_start = &measured_start;
                scope.spawn(move || {
                    let mut seed = seed.wrapping_add(worker as u64 * 1_000_003).max(1);
                    let warm = workload(
                        backend,
                        scenario,
                        worker,
                        Duration::from_millis(200),
                        false,
                        &mut seed,
                        None,
                    );
                    ready.wait();
                    start.wait();
                    // Warmup length must not alter the recorded measured request prefix.
                    seed = seed_for_run.wrapping_add(worker as u64 * 1_000_003).max(1);
                    let measured = workload(
                        backend,
                        scenario,
                        worker,
                        Duration::from_millis(millis),
                        true,
                        &mut seed,
                        Some(*measured_start.get().unwrap()),
                    );
                    (measured, warm.writes)
                })
            })
            .collect();
        ready.wait();
        measured_start.set(Instant::now()).unwrap();
        start.wait();
        let mut rows = Vec::with_capacity(threads);
        let mut warm_writes = 0;
        for handle in handles {
            let (row, warm) = handle.join().unwrap();
            rows.push(row);
            warm_writes += warm;
        }
        (rows, warm_writes)
    });
    let operations: u64 = rows.iter().map(|row| row.operations).sum();
    let writes: u64 = rows.iter().map(|row| row.writes).sum();
    let elapsed = rows
        .iter()
        .map(|row| row.elapsed)
        .max()
        .unwrap()
        .as_secs_f64();
    assert_eq!(backend.total(), 2 * (warm_writes + writes), "lost update");
    let samples: Vec<_> = rows
        .iter_mut()
        .flat_map(|row| std::mem::take(&mut row.nanos))
        .collect();
    let mut reads: Vec<_> = samples
        .iter()
        .filter(|(_, write)| !write)
        .map(|(ns, _)| *ns)
        .collect();
    let mut writes_ns: Vec<_> = samples
        .iter()
        .filter(|(_, write)| *write)
        .map(|(ns, _)| *ns)
        .collect();
    reads.sort_unstable();
    writes_ns.sort_unstable();
    let p99 = |samples: &[u64]| -> String {
        if samples.is_empty() {
            String::new()
        } else {
            samples[((samples.len() as f64 * 0.99).ceil() as usize).saturating_sub(1)].to_string()
        }
    };
    let mut nanos: Vec<_> = samples.into_iter().map(|(ns, _)| ns).collect();
    nanos.sort_unstable();
    let percentile = |q: f64| nanos[((nanos.len() as f64 * q).ceil() as usize).saturating_sub(1)];
    let min = rows.iter().map(|row| row.operations).min().unwrap();
    let max = rows.iter().map(|row| row.operations).max().unwrap();
    println!(
        "backend,scenario,threads,seed,seconds,operations,writes,ops_per_second,sample_count,p50_ns,p95_ns,p99_ns,p999_ns,sampled_max_ns,min_worker_ops,max_worker_ops,read_sample_count,write_sample_count,read_p99_ns,write_p99_ns"
    );
    println!(
        "{backend_name},{name},{threads},{seed},{elapsed:.9},{operations},{writes},{:.3},{},{},{},{},{},{},{min},{max},{},{},{},{}",
        operations as f64 / elapsed,
        nanos.len(),
        percentile(0.5),
        percentile(0.95),
        percentile(0.99),
        percentile(0.999),
        nanos.last().unwrap(),
        reads.len(),
        writes_ns.len(),
        p99(&reads),
        p99(&writes_ns)
    );
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        6,
        "usage: measure <packed-sc|split-sc|rwlock|pair-rwlock|pair-mutex|store> <scenario> <threads> <milliseconds> <seed>"
    );
    let threads = args[3].parse().unwrap();
    let millis = args[4].parse().unwrap();
    let seed = args[5].parse().unwrap();
    match args[1].as_str() {
        "split-sc" => run(
            SplitCells::new(vec![0; PAIRS * 2]),
            &args[1],
            &args[2],
            threads,
            millis,
            seed,
        ),
        "pair-rwlock" => run(
            PairRw((0..PAIRS).map(|_| PairLine(RwLock::new([0; 2]))).collect()),
            &args[1],
            &args[2],
            threads,
            millis,
            seed,
        ),
        "pair-mutex" => run(
            PairMutex((0..PAIRS).map(|_| PairLine(Mutex::new([0; 2]))).collect()),
            &args[1],
            &args[2],
            threads,
            millis,
            seed,
        ),
        "packed-sc" => run(
            AtomicCells::<true>::new(vec![0; PAIRS * 2]),
            &args[1],
            &args[2],
            threads,
            millis,
            seed,
        ),
        "rwlock" => run(
            LockedCells::new(vec![0; PAIRS * 2]),
            &args[1],
            &args[2],
            threads,
            millis,
            seed,
        ),
        "store" => {
            let store = Store::with_capacity(PAIRS * 2);
            for key in 0..PAIRS * 2 {
                store.insert(key, 0);
            }
            run(store, &args[1], &args[2], threads, millis, seed)
        }
        _ => panic!("unknown backend"),
    }
}
