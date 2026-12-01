// Diagnostic binary built against the baseline acceptance lockfile.
use hdrhistogram::Histogram;
use kevy_embedded::{Config, Store as Kevy};
use nazo_state::Store;
use serde_json::json;
use std::hint::black_box;
use std::sync::{Barrier, OnceLock};
use std::time::Instant;

#[path = "../closed/resources.rs"]
#[allow(dead_code)]
mod resources;

type Key = [u8; 16];
enum Engine {
    Nazo(Store<Key, Vec<u8>>),
    Kevy(Kevy),
}
fn key(id: usize) -> Key {
    let mut k = [0; 16];
    k[..8].copy_from_slice(&(id as u64).to_le_bytes());
    k[8..].copy_from_slice(&((id as u64) ^ 0xa190_6f13_9cd7_22ab).to_le_bytes());
    k
}
fn pin(core: usize) {
    let mut cpus = unsafe { std::mem::zeroed() };
    unsafe {
        libc::CPU_SET(core, &mut cpus);
        assert_eq!(
            libc::sched_setaffinity(0, std::mem::size_of_val(&cpus), &cpus),
            0
        );
    }
}
fn cpu(clock: libc::clockid_t) -> u64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(unsafe { libc::clock_gettime(clock, &mut ts) }, 0);
    ts.tv_sec as u64 * 1_000_000_000 + ts.tv_nsec as u64
}
impl Engine {
    fn seed(&self, first: usize, count: usize) {
        let mut value = [0x6e; 64];
        value[16] = 0;
        for i in first..first + count {
            let k = key(i);
            value[..16].copy_from_slice(&k);
            match self {
                Self::Nazo(s) => assert!(s.insert(k, value.to_vec()).is_none()),
                Self::Kevy(s) => assert!(s.set(&k, &value).unwrap()),
            }
        }
    }
    fn getdel(&self, k: &Key) -> Vec<u8> {
        match self {
            Self::Nazo(s) => s.remove(k).unwrap(),
            Self::Kevy(s) => s.getdel(k).unwrap().unwrap(),
        }
    }
    fn delete(&self, k: &Key) -> bool {
        match self {
            Self::Nazo(s) => s.remove(k).is_some(),
            Self::Kevy(s) => s.del(&[k]).unwrap() == 1,
        }
    }
    fn present(&self, k: &Key) -> bool {
        match self {
            Self::Nazo(s) => s.read(k, |v| v.is_some()),
            Self::Kevy(s) => s.get_with(k, |v| v.is_some()).unwrap(),
        }
    }
}
fn histogram() -> Histogram<u64> {
    Histogram::new_with_bounds(1, 60_000_000_000, 3).unwrap()
}
fn main() {
    let a: Vec<_> = std::env::args().skip(1).collect();
    assert_eq!(
        a.len(),
        7,
        "engine operation producer count sample worker-cpus coordinator-cpu"
    );
    let (op, producer) = (a[1].as_str(), a[2].as_str());
    assert!(matches!(op, "getdel" | "hold" | "delete"));
    assert!(matches!(producer, "central" | "same" | "rotate"));
    let n: usize = a[3].parse().unwrap();
    let stride: usize = a[4].parse().unwrap();
    let pins: Vec<usize> = a[5].split(',').map(|s| s.parse().unwrap()).collect();
    let workers = pins.len();
    assert!(n.is_multiple_of(workers));
    let count = n / workers;
    pin(a[6].parse().unwrap());
    let engine = match a[0].as_str() {
        "nazo" => Engine::Nazo(Store::with_shards(0, 256)),
        "kevy" => Engine::Kevy(
            Kevy::open(Config::default().with_shards(256).with_ttl_reaper_manual()).unwrap(),
        ),
        _ => panic!("unknown engine"),
    };
    if producer == "central" {
        engine.seed(0, n);
    }
    let stage = Barrier::new(workers);
    let ready = Barrier::new(workers + 1);
    let start = OnceLock::<Instant>::new();
    let go = Barrier::new(workers + 1);
    let finished = Barrier::new(workers + 1);
    let release = Barrier::new(workers + 1);
    let ticks = resources::ticks_per_second().unwrap();
    let usage = || resources::usage(std::process::id(), ticks);
    let mut all = histogram();
    let (mut sum_inner, mut sum_full, mut end_inner, mut end_full) = (0, 0, 0, 0);
    let (before, after, proc_cpu) = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for (i, &core) in pins.iter().enumerate() {
            let (eng, stage, ready, start, go, finished, release) =
                (&engine, &stage, &ready, &start, &go, &finished, &release);
            handles.push(scope.spawn(move || {
                pin(core);
                // Identical insertion order. In rotate mode a different long-lived
                // worker produces the same contiguous range consumed by worker i.
                for part in 0..workers {
                    if (producer == "same" && i == part)
                        || (producer == "rotate" && i == (part + 1) % workers)
                    {
                        eng.seed(part * count, count);
                    }
                    stage.wait();
                }
                let mut h = histogram();
                let mut held = Vec::new();
                if op == "hold" {
                    held.resize_with(count, Vec::<u8>::new);
                    held.clear();
                }
                ready.wait();
                go.wait();
                let epoch = *start.get().unwrap();
                let cpu0 = cpu(libc::CLOCK_THREAD_CPUTIME_ID);
                for j in 0..count {
                    let k = key(i * count + j);
                    let timer = (stride != 0 && j % stride == 0).then(Instant::now);
                    if op == "delete" {
                        assert!(eng.delete(&k));
                    } else {
                        let v = eng.getdel(&k);
                        assert!(v.len() == 64 && v[..16] == k && v[16] == 0 && v[63] == 0x6e);
                        if op == "hold" {
                            held.push(v);
                        }
                    }
                    if let Some(t) = timer {
                        h.record(t.elapsed().as_nanos().max(1) as u64).unwrap();
                    }
                }
                let inner = epoch.elapsed().as_nanos() as u64;
                let cpu1 = cpu(libc::CLOCK_THREAD_CPUTIME_ID);
                drop(black_box(held));
                let full = epoch.elapsed().as_nanos() as u64;
                let cpu2 = cpu(libc::CLOCK_THREAD_CPUTIME_ID);
                finished.wait();
                release.wait();
                (cpu1 - cpu0, cpu2 - cpu0, inner, full, h)
            }));
        }
        ready.wait();
        let before = usage();
        let p0 = cpu(libc::CLOCK_PROCESS_CPUTIME_ID);
        start.set(Instant::now()).unwrap();
        go.wait();
        finished.wait();
        let pc = cpu(libc::CLOCK_PROCESS_CPUTIME_ID) - p0;
        let after = usage();
        release.wait();
        for handle in handles {
            let (ci, cf, wi, wf, h) = handle.join().unwrap();
            sum_inner += ci;
            sum_full += cf;
            end_inner = end_inner.max(wi);
            end_full = end_full.max(wf);
            all.add(h).unwrap();
        }
        (before, after, pc)
    });
    for i in 0..n {
        assert!(!engine.present(&key(i)));
    }
    println!(
        "{}",
        json!({"engine":a[0],"op":op,"producer":producer,"workers":workers,"n":n,"sample":stride,
        "process_ns":proc_cpu,"worker_inner_ns":sum_inner,"worker_full_ns":sum_full,"wall_inner_ns":end_inner,
        "wall_full_ns":end_full,"samples":all.len(),"p95":all.value_at_quantile(0.95),
        "p99":all.value_at_quantile(0.99),"p999":all.value_at_quantile(0.999),"before":before,"after":after,"verified":n})
    );
}
