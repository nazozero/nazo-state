//! Fixed public Native work with an independent key per operation.
use nazo_state::{ByteStore, native::Native};
use std::{
    env, fs,
    io::{self, Write},
    process::Command,
    sync::Barrier,
    thread,
    time::Instant,
};

fn gate(value: &str, expected: &str) {
    println!("{value}");
    io::stdout().flush().unwrap();
    let mut reply = String::new();
    io::stdin().read_line(&mut reply).unwrap();
    assert_eq!(reply.trim(), expected);
}
fn sched() -> [u64; 2] {
    let text = fs::read_to_string("/proc/thread-self/schedstat").unwrap();
    let v = text
        .split_whitespace()
        .map(|s| s.parse::<u64>().unwrap())
        .collect::<Vec<_>>();
    [v[1], v[2]]
}
fn main() {
    let a = env::args().collect::<Vec<_>>();
    let (op, n, size, batches) = (
        &a[2],
        a[3].parse::<usize>().unwrap(),
        a[4].parse::<usize>().unwrap(),
        a[5].parse::<usize>().unwrap(),
    );
    assert_eq!(a[1], "owners");
    assert!(matches!(op.as_str(), "insert" | "getdel"));
    let cpus = env::var("A_CPUS")
        .unwrap()
        .split(',')
        .map(|v| v.parse::<usize>().unwrap())
        .collect::<Vec<_>>();
    let store = ByteStore::new(256);
    let ready = Barrier::new(n + 1);
    thread::scope(|scope| {
        let mut threads = Vec::new();
        for t in 0..n {
            let (store, ready, cpus) = (&store, &ready, &cpus);
            threads.push(scope.spawn(move || {
                let path = fs::read_link("/proc/thread-self").unwrap();
                assert!(
                    Command::new("taskset")
                        .args([
                            "-pc",
                            &cpus[t].to_string(),
                            path.file_name().unwrap().to_str().unwrap()
                        ])
                        .output()
                        .unwrap()
                        .status
                        .success()
                );
                let db = Native::new(store);
                let keys = (0..batches * 16)
                    .map(|i| format!("w{t:02}:{i:012}").into_bytes())
                    .collect::<Vec<_>>();
                let value = (0..size)
                    .map(|i| (t * 17 + i * 131) as u8)
                    .collect::<Vec<_>>();
                if op == "getdel" {
                    for key in &keys {
                        db.set(key, &value).unwrap();
                    }
                }
                let mut samples = vec![0; batches];
                ready.wait();
                ready.wait();
                let before = sched();
                for (b, sample) in samples.iter_mut().enumerate() {
                    let position = (b >> 2) & 15;
                    for i in 0..16 {
                        let start = (i == position).then(Instant::now);
                        let key = &keys[b * 16 + i];
                        if op == "getdel" {
                            assert_eq!(db.getdel(key).unwrap().as_deref(), Some(value.as_slice()));
                        } else {
                            db.set(key, &value).unwrap();
                        }
                        if let Some(start) = start {
                            *sample = start.elapsed().as_nanos() as u64;
                        }
                    }
                }
                let after = sched();
                ready.wait();
                ready.wait();
                for key in &keys {
                    let actual = db.get(key).unwrap();
                    assert_eq!(
                        actual.as_deref(),
                        if op == "getdel" {
                            None
                        } else {
                            Some(value.as_slice())
                        }
                    );
                }
                (samples, after[0] - before[0], after[1] - before[1])
            }));
        }
        ready.wait();
        gate("ready", "go");
        let start = Instant::now();
        ready.wait();
        ready.wait();
        gate(&start.elapsed().as_nanos().to_string(), "verify");
        ready.wait();
        let (mut lat, mut wait, mut slices) = (Vec::new(), 0, 0);
        for thread in threads {
            let (v, w, s) = thread.join().unwrap();
            lat.extend(v);
            wait += w;
            slices += s;
        }
        lat.sort_unstable();
        let q = |n: usize| lat[(lat.len() * n).div_ceil(1000) - 1];
        println!(
            "{} {} {} {} {} {}",
            q(500),
            q(950),
            q(990),
            q(999),
            wait,
            slices
        );
    });
}
