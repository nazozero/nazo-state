use hdrhistogram::Histogram;
use nazo_state::Store;
use std::sync::{Barrier, mpsc};
use std::time::Instant;

type Key = [u8; 16];
const COUNT: usize = 524_288;

fn key(i: usize) -> Key {
    let mut bytes = [0; 16];
    bytes[..8].copy_from_slice(&(i as u64).to_le_bytes());
    bytes[8..].copy_from_slice(&(i as u64 ^ 0xa190_6f13_9cd7_22ab).to_le_bytes());
    bytes
}

fn pin(core: usize) {
    unsafe {
        let mut cpus = std::mem::zeroed();
        libc::CPU_SET(core, &mut cpus);
        assert_eq!(
            libc::sched_setaffinity(0, std::mem::size_of_val(&cpus), &cpus),
            0
        );
    }
}

fn cpu_ns() -> u64 {
    let mut at = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut at) },
        0
    );
    at.tv_sec as u64 * 1_000_000_000 + at.tv_nsec as u64
}

fn histogram() -> Histogram<u64> {
    Histogram::new_with_bounds(1, 60_000_000_000, 3).unwrap()
}

// Both booleans are compile-time constants for the complete loop. Clocked
// pairs sample the same offsets on both arms (one of every four calls).
#[inline(never)]
fn period<const DIRECT: bool, const TIMED: bool>(
    s: &Store<Key, Vec<u8>>,
    worker: usize,
    pair: usize,
    h: &mut Histogram<u64>,
) {
    let offset = (worker + pair) % 4;
    let count = COUNT / 4;
    for j in 0..count {
        let k = key(worker * count + j);
        let timer = (TIMED && j % 4 == offset).then(Instant::now);
        {
            let value = if DIRECT {
                s.remove_direct(&k)
            } else {
                s.remove(&k)
            }
            .unwrap();
            assert!(value.len() == 64 && value[..16] == k && value[16] <= 1 && value[63] == 0x6e);
        }
        if let Some(t) = timer {
            h.record(t.elapsed().as_nanos().max(1) as u64).unwrap();
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    assert_eq!(
        args.len(),
        5,
        "sample-every(0 or 4) first-arm(B or D) pairs coordinator worker-list"
    );
    let timed = match &*args[0] {
        "0" => false,
        "4" => true,
        _ => panic!("invalid stride"),
    };
    let first_direct = match &*args[1] {
        "D" => true,
        "B" => false,
        _ => panic!("invalid arm"),
    };
    let pairs: usize = args[2].parse().unwrap();
    assert!(pairs > 0 && pairs.is_multiple_of(2));
    pin(args[3].parse().unwrap());
    let pins: Vec<usize> = args[4].split(',').map(|p| p.parse().unwrap()).collect();
    assert_eq!(pins.len(), 4);
    let s = Store::<Key, Vec<u8>>::with_shards(0, 256);
    let spins = (0..pairs)
        .flat_map(|pair| {
            let first = first_direct ^ (pair % 2 == 1);
            [(pair, first), (pair, !first)]
        })
        .collect::<Vec<_>>();
    let ready = Barrier::new(5);
    let start = Barrier::new(5);
    let (tx, rx) = mpsc::channel();
    println!("stride,first,pair,position,arm,n,wall_ns,worker_ns,samples,p95,p99,p999");
    std::thread::scope(|scope| {
        for (worker, core) in pins.into_iter().enumerate() {
            let (s, ready, start, spins, tx) = (&s, &ready, &start, &spins, tx.clone());
            scope.spawn(move || {
                pin(core);
                for &(pair, direct) in spins {
                    let mut h = histogram();
                    ready.wait();
                    start.wait();
                    let cpu_start = cpu_ns();
                    match (direct, timed) {
                        (false, false) => period::<false, false>(s, worker, pair, &mut h),
                        (true, false) => period::<true, false>(s, worker, pair, &mut h),
                        (false, true) => period::<false, true>(s, worker, pair, &mut h),
                        (true, true) => period::<true, true>(s, worker, pair, &mut h),
                    }
                    let end = Instant::now();
                    let cpu = cpu_ns() - cpu_start;
                    tx.send((end, cpu, h)).unwrap();
                }
            });
        }
        for (index, &(pair, direct)) in spins.iter().enumerate() {
            let mut value = [0x6e; 64];
            value[16] = 0;
            for i in 0..COUNT {
                let k = key(i);
                value[..16].copy_from_slice(&k);
                assert!(s.insert(k, value.to_vec()).is_none());
            }
            for i in 0..8192 {
                assert!(s.read(&key(i), |v| v.is_some()));
            }
            let mut h = histogram();
            ready.wait();
            let began = Instant::now();
            start.wait();
            let (mut end, mut cpu) = (began, 0);
            for _ in 0..4 {
                let (stop, cost, local) = rx.recv().unwrap();
                end = end.max(stop);
                cpu += cost;
                h.add(&local).unwrap();
            }
            for i in 0..COUNT {
                assert!(s.read(&key(i), |v| v.is_none()));
            }
            assert_eq!(h.len(), if timed { (COUNT / 4) as u64 } else { 0 });
            let latency = |q| if timed { h.value_at_quantile(q) } else { 0 };
            println!(
                "{},{},{},{},{},{},{},{},{},{},{},{}",
                args[0],
                args[1],
                pair,
                index % 2,
                if direct { "D" } else { "B" },
                COUNT,
                end.duration_since(began).as_nanos(),
                cpu,
                h.len(),
                latency(0.95),
                latency(0.99),
                latency(0.999)
            );
        }
    });
}
