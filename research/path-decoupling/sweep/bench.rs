use nazo_state::ByteStore;
use std::{
    env, fs,
    hint::black_box,
    process::Command,
    sync::Barrier,
    thread,
    time::{Duration, Instant},
};

fn pin(cpu: &str) {
    let tid = fs::read_link("/proc/thread-self").unwrap();
    let tid = tid.file_name().unwrap();
    let result = Command::new("taskset")
        .args(["-pc", cpu])
        .arg(tid)
        .output()
        .unwrap();
    assert!(result.status.success());
}

fn cpu_ns() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // The Linux clock writes into one initialized timespec in this thread.
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) },
        0
    );
    time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
}

fn q(samples: &[u64], permille: usize) -> u64 {
    samples[(samples.len() * permille).div_ceil(1000) - 1]
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let workload = &args[1];
    let count: u64 = args[2].parse().unwrap();
    let shards = args[3].parse().unwrap();
    pin(&args[4]);
    let db = ByteStore::new(shards);
    let future = Instant::now() + Duration::from_secs(7200);
    let dense = workload == "dense";
    let expires = matches!(workload.as_str(), "due" | "edge-due");
    // Leave one addressable slot for the trigger, at exactly the inspection limit.
    let initial_deadlines = if workload.starts_with("edge-") {
        count / 8 - 1
    } else {
        16
    };
    for i in 0..count {
        db.put(&i.to_le_bytes(), b"x", dense.then_some(future))
            .unwrap();
    }
    for i in 0..initial_deadlines {
        db.put(&i.to_le_bytes(), b"x", Some(future)).unwrap();
    }
    let concurrent = workload == "reader";
    let mut wall = Vec::new();
    let mut cpu = 0;
    let mut examined = 0;
    let mut removed = 0;
    let mut latency = Vec::new();
    let mut service = Vec::new();
    let barrier = Barrier::new(if concurrent { 2 } else { 1 });
    thread::scope(|scope| {
        if concurrent {
            let (db, barrier, latency, service, reader_cpu) =
                (&db, &barrier, &mut latency, &mut service, &args[5]);
            scope.spawn(move || {
                pin(reader_cpu);
                barrier.wait();
                let start = Instant::now() + Duration::from_millis(10);
                for i in 0..12000u64 {
                    let expected = start + Duration::from_micros(100 * i);
                    while Instant::now() < expected {
                        std::hint::spin_loop();
                    }
                    let issued = Instant::now();
                    db.read(&((i * 31337) % count).to_le_bytes(), |v| {
                        assert_eq!(v, Some(&b"x"[..]))
                    });
                    let end = Instant::now();
                    latency.push((end - expected).as_nanos() as u64);
                    service.push((end - issued).as_nanos() as u64);
                }
            });
        }
        let rounds = if concurrent {
            100
        } else if count >= 1_000_000 || dense {
            40
        } else {
            160
        };
        barrier.wait();
        let start = Instant::now() + Duration::from_millis(10);
        let begin_cpu = cpu_ns();
        for i in 0..rounds {
            if concurrent {
                let target = start + Duration::from_millis(12 * i);
                if let Some(left) = target.checked_duration_since(Instant::now()) {
                    thread::sleep(left);
                }
            }
            let key = (count + 1).to_le_bytes();
            let due = Instant::now();
            db.put(&key, b"x", Some(due)).unwrap();
            if !expires {
                db.put(
                    &key,
                    b"x",
                    if workload == "cancel" {
                        None
                    } else {
                        Some(future)
                    },
                )
                .unwrap();
            }
            let start = Instant::now();
            let stats = db.sweep_budget(shards);
            wall.push(start.elapsed().as_nanos() as u64);
            examined += stats.examined;
            removed += stats.removed;
            assert_eq!(stats.removed, usize::from(expires));
            black_box(stats);
        }
        cpu = cpu_ns() - begin_cpu;
    });
    assert_eq!(db.resident_len(), count as usize + usize::from(!expires));
    assert_eq!(db.expiration(&0u64.to_le_bytes()), Some(Some(future)));
    wall.sort_unstable();
    latency.sort_unstable();
    service.sort_unstable();
    let pss = fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let pss = pss
        .lines()
        .find(|s| s.starts_with("Pss:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap();
    println!(
        "{},{count},{shards},{},{},{},{},{},{},{},{},{},{},{pss}",
        workload,
        wall.len(),
        q(&wall, 500),
        q(&wall, 990),
        cpu / wall.len() as u64,
        examined,
        removed,
        latency.len(),
        if concurrent { q(&latency, 990) } else { 0 },
        if concurrent { q(&latency, 999) } else { 0 },
        if concurrent { q(&service, 990) } else { 0 }
    );
}
