//! Public memory usage including writer handoff. No test-only API, no hidden writes.
use nazo_state::ByteStore;
use std::{
    hint::black_box,
    sync::{
        Barrier,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
fn key(worker: usize, j: usize) -> [u8; 8] {
    ((worker * 65536 + j % 256) as u64).to_le_bytes()
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let arm = &args[1];
    let r = &args[2];
    let writers: usize = args[3].parse().unwrap();
    let readers: usize = args[4].parse().unwrap();
    let rate: u64 = args[5].parse().unwrap();
    let ops: usize = args[6].parse().unwrap();
    let store = ByteStore::new(256);
    let live = writers.max(1);
    let v = [4; 32];
    let finish = AtomicBool::new(false);
    let phased = Barrier::new(1 + writers + readers);
    for i in 0..live {
        store.set(&key(i, 0), &v)
    }
    // Separate population worker and an idle readback with the same number of keys.
    if writers == 0 && rate == 1 {
        thread::scope(|s| {
            s.spawn(|| {
                store.set(b"staging!", &v);
                drop(store.take(b"staging!").unwrap())
            });
        });
    }
    let mut samples = 0u64;
    let mut bad_keys = 0u64;
    let mut bad_bytes = 0u64;
    let ns = if writers == 0 {
        let start = Instant::now();
        for _ in 0..ops {
            let view = black_box(black_box(&store).memory_usage());
            bad_keys += u64::from(view.keys != 1);
            bad_bytes += u64::from(view.payload_bytes != 40);
        }
        samples = ops as u64;
        start.elapsed().as_nanos()
    } else {
        thread::scope(|s| {
            let mut agents = Vec::new();
            let mut workers = Vec::new();
            for _ in 0..readers {
                agents.push(s.spawn(|| {
                    let mut bad_keys = 0u64;
                    let mut bad_bytes = 0u64;
                    let mut samples = 0u64;
                    phased.wait();
                    loop {
                        let observed = black_box(store.memory_usage());
                        bad_keys += u64::from(!(writers..=writers * 2).contains(&observed.keys));
                        bad_bytes += u64::from(
                            !(writers * 40..=writers * 80).contains(&observed.payload_bytes)
                                || observed.payload_bytes % 40 != 0,
                        );
                        samples += 1;
                        if finish.load(Ordering::Acquire) {
                            break;
                        }
                        if rate != 0 {
                            thread::sleep(Duration::from_micros(rate));
                        }
                    }
                    (samples, bad_keys, bad_bytes)
                }));
            }
            for i in 0..writers {
                let phased = &phased;
                let store = &store;
                workers.push(s.spawn(move || {
                    phased.wait();
                    for j in 0..ops {
                        store.set(&key(i, j + 1), &v);
                        assert_eq!(store.take(&key(i, j)).unwrap(), v);
                    }
                }));
            }
            let start = Instant::now();
            phased.wait();
            for h in workers {
                h.join().unwrap()
            }
            let ret = start.elapsed().as_nanos();
            finish.store(true, Ordering::Release);
            for h in agents {
                let (a, b, c) = h.join().unwrap();
                samples += a;
                bad_keys += b;
                bad_bytes += c;
            }
            ret
        })
    };
    let m = store.memory_usage();
    assert_eq!((m.keys, m.payload_bytes), (live, live * 40));
    assert!(m.peak_bytes >= m.allocated_bytes);
    println!(
        "{{\"arm\":\"{arm}\",\"r\":{r},\"writers\":{writers},\"readers\":{readers},\"pause_us\":{rate},\"ops\":{ops},\"ns\":{ns},\"samples\":{samples},\"bad_keys\":{bad_keys},\"bad_bytes\":{bad_bytes},\"allocated\":{}}}",
        m.allocated_bytes
    );
    assert_eq!((bad_keys, bad_bytes), (0, 0));
}
