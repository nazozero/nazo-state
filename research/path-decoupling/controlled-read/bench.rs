use nazo_state::ByteStore;
use std::{
    fs,
    hint::spin_loop,
    process::Command,
    sync::{Barrier, atomic::{AtomicU64, Ordering}},
    thread,
    time::{Duration, Instant},
};

fn pin(cpu: &str) {
    let tid = fs::read_link("/proc/thread-self").unwrap();
    assert!(Command::new("taskset").args(["-pc", cpu]).arg(tid.file_name().unwrap())
        .output().unwrap().status.success());
}

fn wait_until(at: Instant) {
    let remaining = at.saturating_duration_since(Instant::now());
    if remaining > Duration::from_micros(250) {
        thread::sleep(remaining - Duration::from_micros(200));
    }
    while Instant::now() < at { spin_loop(); }
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let sweep = match args[1].as_str() { "sweep" => true, "idle" => false, _ => unreachable!() };
    let count: usize = args[2].parse().unwrap();
    pin("0");
    let db = ByteStore::new(1);
    const PERMANENT: u64 = 1_000_000;
    for i in 0..PERMANENT { db.set(&i.to_be_bytes(), b"v"); }
    let far = Instant::now() + Duration::from_secs(3600);
    for i in PERMANENT..PERMANENT + 16 {
        db.put(&i.to_be_bytes(), b"x", Some(far)).unwrap();
    }
    let key = PERMANENT.to_be_bytes();
    let origin = Instant::now();
    let next = AtomicU64::new(0);
    let barrier = Barrier::new(2);
    let mut sweeps = Vec::with_capacity(count);
    let mut reads = Vec::with_capacity(count);
    thread::scope(|scope| {
        let reader = scope.spawn(|| {
            pin("1");
            let mut samples = Vec::with_capacity(count);
            for ix in 0..count {
                barrier.wait();
                let start = origin + Duration::from_nanos(next.load(Ordering::Acquire));
                let at = start + Duration::from_micros(100);
                let probe = ((ix as u64 * 49_999 + 7) % PERMANENT).to_be_bytes();
                wait_until(at);
                let issued = Instant::now();
                let matched = db.read(&probe, |row| row == Some(&b"v"[..]));
                let completed = Instant::now();
                assert!(matched);
                samples.push((issued, completed));
                barrier.wait();
            }
            samples
        });
        for _ in 0..count {
            let plan = Instant::now() + Duration::from_micros(800);
            db.put(&key, b"x", Some(plan)).unwrap();
            db.put(&key, b"x", Some(far)).unwrap();
            next.store((plan-origin).as_nanos() as u64, Ordering::Release);
            barrier.wait();
            wait_until(plan);
            let start = Instant::now();
            let examined = if sweep {
                let s = db.sweep_budget(1);
                assert_eq!(s.removed, 0);
                s.examined
            } else { 0 };
            let end = Instant::now();
            sweeps.push((plan,start,end,examined));
            barrier.wait();
            // Equalize the next stale wake on both arms, after the timed read has returned.
            if !sweep { assert_eq!(db.sweep_budget(1).removed, 0); }
        }
        reads = reader.join().unwrap();
    });
    assert_eq!(db.resident_len(), PERMANENT as usize + 16);
    for i in PERMANENT..PERMANENT + 16 { assert_eq!(db.expiration(&i.to_be_bytes()), Some(Some(far))); }
    for (ix,((plan, enter, exit, examined),(issue, returned))) in sweeps.into_iter().zip(reads).enumerate() {
        let ns = |t: Instant| (t-origin).as_nanos();
        println!("{ix},{},{},{},{},{},{},{examined}", ns(plan), ns(plan)+100_000, ns(enter), ns(exit), ns(issue), ns(returned));
    }
}
