//! Observability counterexample. A single serialized writer always retains at
//! least one key. The other live key is published before the old one is taken.
use nazo_state::ByteStore;
use std::{
    hint::black_box,
    sync::{
        Barrier,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Instant,
};

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let arm = &args[1];
    let r = &args[2];
    let readers: usize = args[3].parse().unwrap();
    let db = ByteStore::new(256);
    let start = Barrier::new(readers + 1);
    let finished = AtomicBool::new(false);
    let keys: Vec<_> = (0..256u64).map(u64::to_le_bytes).collect();
    let val = [5u8; 32];
    let turns = 1usize << 20;
    db.set(&keys[0], &val);
    thread::scope(|scope| {
        let threads: Vec<_> = (0..readers)
            .map(|_| {
                scope.spawn(|| {
                    let (mut samples, mut bad_keys, mut bad_payload) = (0u64, 0u64, 0u64);
                    start.wait();
                    while !finished.load(Ordering::Acquire) {
                        let m = black_box(db.memory_usage());
                        bad_keys += u64::from(!matches!(m.keys, 1 | 2));
                        bad_payload += u64::from(!matches!(m.payload_bytes, 40 | 80));
                        samples += 1;
                    }
                    (samples, bad_keys, bad_payload)
                })
            })
            .collect();
        start.wait();
        let now = Instant::now();
        for i in 0..turns {
            db.set(&keys[(i + 1) & 255], &val);
            assert_eq!(db.take(&keys[i & 255]).unwrap(), val);
        }
        let ns = now.elapsed().as_nanos();
        finished.store(true, Ordering::Release);
        let (mut samples, mut key_errors, mut payload_errors) = (0, 0, 0);
        for t in threads {
            let (n, k, p) = t.join().unwrap();
            samples += n;
            key_errors += k;
            payload_errors += p;
        }
        let end = db.memory_usage();
        assert_eq!((end.keys, end.payload_bytes), (1, 40));
        println!(
            "{{\"arm\":\"{arm}\",\"r\":{r},\"readers\":{readers},\"turns\":{turns},\"ns\":{ns},\"samples\":{samples},\"bad_keys\":{key_errors},\"bad_payload\":{payload_errors}}}"
        );
    });
}
