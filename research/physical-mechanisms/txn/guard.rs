// Compile with --cfg nazo_main and link nazo_state to measure the public API.
#[cfg(nazo_main)]
mod bridge;
#[cfg(nazo_main)]
mod pacing;
#[cfg(not(nazo_main))]
use Store as MeasuredStore;
#[cfg(nazo_main)]
use bridge::MainStore as MeasuredStore;
use std::array;
use std::hint::black_box;
use std::sync::{Barrier, Mutex, MutexGuard, TryLockError};
use std::time::Instant;

const WIDTH: usize = 4;
const EAGER: u8 = 0;
const PREFIX: u8 = 1;
const PROBE: u8 = 2;
const RETAIN: u8 = 3;
#[cfg(nazo_main)]
const ADAPT: u8 = 4;
type Word = [u8; 8];
type Guard<'a> = MutexGuard<'a, Vec<Word>>;

#[derive(Clone, Copy, Debug)]
struct Request {
    keys: [usize; WIDTH],
    n: usize,
    floor: u64,
    read: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reply {
    Read([u64; WIDTH]),
    Applied(bool),
}

fn initial(k: usize) -> u64 {
    100_000 + (mix(k as u64) % 1024)
}
fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
fn next(r: &mut u64) -> u64 {
    *r = r.wrapping_add(0x9e3779b97f4a7c15);
    mix(*r)
}
struct Store {
    shards: Vec<Mutex<Vec<Word>>>,
}
impl Store {
    fn new(keys: usize, shards: usize) -> Self {
        let shards = (0..shards)
            .map(|s| {
                Mutex::new(
                    (s..keys)
                        .step_by(shards)
                        .map(|k| initial(k).to_le_bytes())
                        .collect(),
                )
            })
            .collect();
        Self { shards }
    }
    fn split(&self, key: usize) -> (usize, usize) {
        (key % self.shards.len(), key / self.shards.len())
    }
    fn all(&self, nkeys: usize) -> Vec<u64> {
        (0..nkeys)
            .map(|k| {
                let (s, i) = self.split(k);
                u64::from_le_bytes(self.shards[s].lock().unwrap()[i])
            })
            .collect()
    }
    fn apply<const MODE: u8>(&self, req: &Request, cnt: &mut Counts) -> Reply {
        let (source, row) = self.split(req.keys[0]);
        let mut first = None;
        if !req.read && MODE >= PROBE {
            let guard = self.shards[source].lock().unwrap();
            cnt.locked += 1;
            if u64::from_le_bytes(guard[row]) < req.floor {
                return Reply::Applied(false);
            }
            if MODE == RETAIN {
                first = Some(guard);
            }
        }
        let mut ranks = [usize::MAX; WIDTH];
        for (s, k) in ranks.iter_mut().zip(&req.keys[..req.n]) {
            *s = self.split(*k).0;
        }
        ranks[..req.n].sort_unstable();
        let mut distinct = 1;
        for i in 1..req.n {
            if ranks[i] != ranks[distinct - 1] {
                ranks[distinct] = ranks[i];
                distinct += 1;
            }
        }
        let ranks = &ranks[..distinct];
        let mut guards: [Option<Guard<'_>>; WIDTH] = array::from_fn(|_| None);
        for (idx, &s) in ranks.iter().enumerate() {
            let guard = if s == source && first.is_some() {
                first.take().unwrap()
            } else if s < source && first.is_some() {
                // Never block while holding a higher rank. A failed try releases
                // this entire partial set before taking the canonical slow path.
                match self.shards[s].try_lock() {
                    Ok(guard) => {
                        cnt.locked += 1;
                        guard
                    }
                    Err(TryLockError::WouldBlock) => {
                        drop(first.take());
                        drop(guards);
                        cnt.restarts += 1;
                        return self.ordered(req, ranks, cnt);
                    }
                    Err(TryLockError::Poisoned(_)) => panic!("poisoned store"),
                }
            } else {
                cnt.locked += 1;
                self.shards[s].lock().unwrap()
            };
            if MODE == PREFIX
                && !req.read
                && s == source
                && u64::from_le_bytes(guard[row]) < req.floor
            {
                return Reply::Applied(false);
            }
            guards[idx] = Some(guard);
        }
        self.finish(req, ranks, &mut guards, MODE == PREFIX || MODE == RETAIN)
    }
    fn ordered(&self, req: &Request, ranks: &[usize], cnt: &mut Counts) -> Reply {
        let (source, row) = self.split(req.keys[0]);
        let mut guards = array::from_fn(|_| None);
        for (idx, &s) in ranks.iter().enumerate() {
            let guard = self.shards[s].lock().unwrap();
            cnt.locked += 1;
            if s == source && u64::from_le_bytes(guard[row]) < req.floor {
                return Reply::Applied(false);
            }
            guards[idx] = Some(guard);
        }
        self.finish(req, ranks, &mut guards, true)
    }
    fn finish(
        &self,
        req: &Request,
        ranks: &[usize],
        guards: &mut [Option<Guard<'_>>; WIDTH],
        checked: bool,
    ) -> Reply {
        let location = |k: usize| {
            let (s, row) = self.split(k);
            (ranks.binary_search(&s).unwrap(), row)
        };
        if req.read {
            let mut vals = [0; WIDTH];
            for (v, &k) in vals.iter_mut().zip(&req.keys[..req.n]) {
                let (s, row) = location(k);
                *v = u64::from_le_bytes(guards[s].as_ref().unwrap()[row]);
            }
            return Reply::Read(vals);
        }
        let (s, row) = location(req.keys[0]);
        let from = &mut guards[s].as_mut().unwrap()[row];
        let balance = u64::from_le_bytes(*from);
        if !checked && balance < req.floor {
            return Reply::Applied(false);
        }
        *from = (balance - (req.n - 1) as u64).to_le_bytes();
        for &k in &req.keys[1..req.n] {
            let (s, row) = location(k);
            let dest = &mut guards[s].as_mut().unwrap()[row];
            *dest = (u64::from_le_bytes(*dest) + 1).to_le_bytes();
        }
        Reply::Applied(true)
    }
}
#[derive(Default)]
struct Counts {
    #[cfg(nazo_main)]
    guard_score: u8,
    #[cfg(nazo_main)]
    probes: u64,
    locked: u64,
    restarts: u64,
    failed: u64,
    reads: u64,
}
#[derive(Clone, Copy)]
struct Work {
    phase: usize,
    keys: usize,
    shards: usize,
    workers: usize,
    width: usize,
    read_pct: u64,
    high_floor_pct: u64,
    hot: usize,
    hot_pct: u64,
}
fn work(name: &str) -> Work {
    let base = Work {
        phase: 0,
        keys: 32768,
        shards: 64,
        workers: 6,
        width: 4,
        read_pct: 20,
        high_floor_pct: 75,
        hot: 16,
        hot_pct: 0,
    };
    match name {
        "spread_reject" => base,
        "single_accept" => Work {
            workers: 1,
            high_floor_pct: 0,
            ..base
        },
        "pure_read" => Work {
            read_pct: 100,
            hot_pct: 80,
            ..base
        },
        "phases" => Work {
            phase: 1024,
            ..base
        },
        "alternating" => Work { phase: 1, ..base },
        "spread_accept" => Work {
            high_floor_pct: 0,
            ..base
        },
        "hot_reject" => Work {
            hot_pct: 90,
            ..base
        },
        "hot_accept" => Work {
            hot_pct: 90,
            high_floor_pct: 0,
            ..base
        },
        "read_heavy" => Work {
            read_pct: 95,
            hot_pct: 80,
            ..base
        },
        "pair" => Work { width: 2, ..base },
        "single_thread" => Work { workers: 1, ..base },
        "one_shard" => Work {
            shards: 1,
            high_floor_pct: 0,
            ..base
        },
        _ => panic!("unknown workload"),
    }
}
fn gen_req(w: Work, r: &mut u64) -> Request {
    let mut keys = [0; WIDTH];
    let width = w.width;
    for i in 0..width {
        loop {
            let range = if next(r) % 100 < w.hot_pct {
                w.hot
            } else {
                w.keys
            };
            let x = next(r) as usize % range;
            if !keys[..i].contains(&x) {
                keys[i] = x;
                break;
            }
        }
    }
    let read = next(r) % 100 < w.read_pct;
    let floor = if next(r) % 100 < w.high_floor_pct {
        104_096
    } else {
        95_904
    };
    Request {
        keys,
        n: width,
        floor,
        read,
    }
}
fn run<const MODE: u8>(store: &MeasuredStore, w: Work, n: usize, seed: u64) {
    let start = Barrier::new(w.workers + 1);
    let ready = Barrier::new(w.workers + 1);
    let mut results = Vec::new();
    let traces: Vec<Vec<Request>> = (0..w.workers)
        .map(|t| {
            let mut rng = mix(seed ^ t as u64);
            (0..n)
                .map(|i| {
                    let mut req = gen_req(w, &mut rng);
                    if w.phase > 0 {
                        req.floor = if (i / w.phase) % 2 == 0 {
                            104_096
                        } else {
                            95_904
                        };
                    }
                    req
                })
                .collect()
        })
        .collect();
    let (elapsed, cpu) = std::thread::scope(|scope| {
        let mut threads = Vec::new();
        for t in 0..w.workers {
            let (store, ready, start, requests) = (store, &ready, &start, &traces[t]);
            threads.push(scope.spawn(move || {
                let mut samples = Vec::with_capacity(n / 32 + 1);
                let mut counts = Counts::default();
                ready.wait();
                start.wait();
                for (i, req) in requests.iter().enumerate() {
                    let sample = (mix(i as u64 ^ seed ^ ((t as u64) << 32)) & 31) == 0;
                    let clock = sample.then(Instant::now);
                    let reply = black_box(store.apply::<MODE>(black_box(req), &mut counts));
                    if let Some(clock) = clock {
                        samples.push(clock.elapsed().as_nanos() as u64);
                    }
                    match reply {
                        Reply::Read(_) => counts.reads += 1,
                        Reply::Applied(false) => counts.failed += 1,
                        _ => (),
                    }
                }
                (counts, samples)
            }));
        }
        ready.wait();
        let cpu_start = cpu_ns();
        let before = Instant::now();
        start.wait();
        // Join handles return the actual per-thread end result. The thread loop
        // must finish before elapsed time is taken; pooling samples happens later.
        for h in threads {
            results.push(h.join().unwrap());
        }
        (before.elapsed().as_secs_f64(), cpu_ns() - cpu_start)
    });
    let mut counts = Counts::default();
    let mut samples = Vec::new();
    for (c, mut times) in results {
        #[cfg(nazo_main)]
        {
            counts.probes += c.probes;
        }
        counts.locked += c.locked;
        counts.restarts += c.restarts;
        counts.failed += c.failed;
        counts.reads += c.reads;
        samples.append(&mut times);
    }
    samples.sort_unstable();
    let p99 = samples[(samples.len() * 99).div_ceil(100) - 1];
    let total = n * w.workers;
    let balances = store.all(w.keys);
    assert_eq!(
        balances.iter().sum::<u64>(),
        (0..w.keys).map(initial).sum::<u64>()
    );
    print!(
        "{:.2},{:.2},{},{},{},{},{},{}",
        total as f64 / elapsed,
        cpu as f64 / total as f64,
        p99,
        counts.locked,
        counts.restarts,
        counts.failed,
        counts.reads,
        samples.len()
    );
    #[cfg(nazo_main)]
    print!(",{}", counts.probes);
    println!();
}
#[cfg(target_os = "linux")]
fn cpu_ns() -> i64 {
    #[repr(C)]
    struct Ts {
        sec: std::os::raw::c_long,
        ns: std::os::raw::c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(id: i32, tp: *mut Ts) -> i32;
    }
    let mut t = Ts { sec: 0, ns: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    t.sec as i64 * 1_000_000_000 + t.ns as i64
}
#[cfg(not(target_os = "linux"))]
fn cpu_ns() -> i64 {
    0
}
fn main() {
    let a: Vec<_> = std::env::args().collect();
    assert!(
        (5..=6).contains(&a.len()),
        "mode workload operations_per_worker seed [aggregate arrival rate]"
    );
    let w = work(&a[2]);
    let n = a[3].parse().unwrap();
    let seed = a[4].parse().unwrap();
    let store = MeasuredStore::new(w.keys, w.shards);
    for mode in a[1].split(',') {
        #[cfg(nazo_main)]
        {
            store.reset(w.keys);
            if let Some(rate) = a.get(5) {
                let rate: u64 = rate.parse().unwrap();
                match mode {
                    "eager" => pacing::run::<EAGER>(&store, w, n, seed, rate),
                    "probe" => pacing::run::<PROBE>(&store, w, n, seed, rate),
                    _ => panic!("unsupported pacing mode"),
                }
                continue;
            }
        }
        match mode {
            #[cfg(nazo_main)]
            "adapt" => run::<ADAPT>(&store, w, n, seed),
            "eager" => run::<EAGER>(&store, w, n, seed),
            "prefix" => run::<PREFIX>(&store, w, n, seed),
            "probe" => run::<PROBE>(&store, w, n, seed),
            "retain" => run::<RETAIN>(&store, w, n, seed),
            _ => panic!("unknown mode"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    fn reference(state: &mut [u64], r: Request) -> Reply {
        if r.read {
            let mut out = [0; WIDTH];
            for i in 0..r.n {
                out[i] = state[r.keys[i]];
            }
            Reply::Read(out)
        } else if state[r.keys[0]] < r.floor {
            Reply::Applied(false)
        } else {
            state[r.keys[0]] -= (r.n - 1) as u64;
            for &k in &r.keys[1..r.n] {
                state[k] += 1;
            }
            Reply::Applied(true)
        }
    }
    #[derive(Clone)]
    struct Event {
        start: usize,
        end: usize,
        req: Request,
        reply: Reply,
    }
    fn linearizable(hist: &[Event], pending: u16, state: &[u64], final_state: &[u64]) -> bool {
        if pending == 0 {
            return state == final_state;
        }
        for (i, e) in hist.iter().enumerate() {
            if pending & (1 << i) == 0 {
                continue;
            }
            if hist
                .iter()
                .enumerate()
                .any(|(j, p)| pending & (1 << j) != 0 && p.end < e.start)
            {
                continue;
            }
            let mut new = state.to_owned();
            if reference(&mut new, e.req) == e.reply
                && linearizable(hist, pending ^ (1 << i), &new, final_state)
            {
                return true;
            }
        }
        false
    }
    fn histories<const MODE: u8>() {
        let w = Work {
            phase: 0,
            keys: 5,
            shards: 2,
            workers: 3,
            width: 4,
            read_pct: 40,
            high_floor_pct: 50,
            hot: 4,
            hot_pct: 30,
        };
        for seed in 0..100 {
            let store = MeasuredStore::new(w.keys, w.shards);
            let clock = AtomicUsize::new(0);
            let wave = Barrier::new(3);
            let mut history = Vec::new();
            std::thread::scope(|scope| {
                let (wave, store, clock) = (&wave, &store, &clock);
                let mut handles = Vec::new();
                for t in 0..3 {
                    handles.push(scope.spawn(move || {
                        let mut rng = mix(t ^ (seed * 3433));
                        let mut cnt = Counts::default();
                        let mut out = Vec::new();
                        for _ in 0..3 {
                            let mut req = gen_req(w, &mut rng);
                            req.n = 2 + (next(&mut rng) % 3) as usize;
                            req.floor = initial(req.keys[0]) + next(&mut rng) % 3 - 1;
                            wave.wait();
                            let start = clock.fetch_add(1, Ordering::SeqCst);
                            let reply = store.apply::<MODE>(&req, &mut cnt);
                            let end = clock.fetch_add(1, Ordering::SeqCst);
                            out.push(Event {
                                start,
                                end,
                                req,
                                reply,
                            });
                        }
                        out
                    }));
                }
                for h in handles {
                    history.extend(h.join().unwrap());
                }
            });
            let init: Vec<_> = (0..w.keys).map(initial).collect();
            assert!(
                linearizable(
                    &history,
                    (1 << history.len()) - 1,
                    &init,
                    &store.all(w.keys)
                ),
                "mode {MODE} seed {seed}"
            );
        }
    }
    #[test]
    fn concurrent_histories() {
        histories::<EAGER>();
        #[cfg(nazo_main)]
        histories::<ADAPT>();
        #[cfg(not(nazo_main))]
        histories::<PREFIX>();
        histories::<PROBE>();
        #[cfg(not(nazo_main))]
        histories::<RETAIN>();
    }
    #[test]
    fn rejects_torn_observation() {
        let req = Request {
            keys: [0, 1, 0, 0],
            n: 2,
            floor: 1,
            read: false,
        };
        let hist = [
            Event {
                start: 0,
                end: 3,
                req,
                reply: Reply::Applied(true),
            },
            Event {
                start: 1,
                end: 2,
                req: Request { read: true, ..req },
                reply: Reply::Read([8, 9, 0, 0]),
            },
        ];
        assert!(!linearizable(&hist, 3, &[9, 9], &[8, 10]));
    }
}
