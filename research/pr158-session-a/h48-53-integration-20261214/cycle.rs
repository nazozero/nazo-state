//! Complete GETDEL/validate/drop/SET cycles over a bounded resident key set.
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
    let s = fs::read_to_string("/proc/thread-self/schedstat").unwrap();
    let mut v = s.split_whitespace().skip(1).map(|n| n.parse().unwrap());
    [v.next().unwrap(), v.next().unwrap()]
}
fn main() {
    let a = env::args().collect::<Vec<_>>();
    assert_eq!(a[1], "cycle");
    let (op, n, size, batches) = (
        a[2].as_str(),
        a[3].parse::<usize>().unwrap(),
        a[4].parse::<usize>().unwrap(),
        a[5].parse::<usize>().unwrap(),
    );
    assert!(matches!(op, "equal" | "variable" | "skewed"));
    assert_eq!(size, if op == "equal" { 64 } else { 4096 });
    let cpus = env::var("A_CPUS")
        .unwrap()
        .split(',')
        .map(|v| v.parse::<usize>().unwrap())
        .collect::<Vec<_>>();
    assert!(n > 0 && n <= cpus.len() && batches > 0);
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
                            path.file_name().unwrap().to_str().unwrap(),
                        ])
                        .output()
                        .unwrap()
                        .status
                        .success()
                );
                let db = Native::new(store);
                let keys = (0..1024)
                    .map(|i| format!("w{t:02}:{i:012}").into_bytes())
                    .collect::<Vec<_>>();
                let values = [64, size].map(|len| {
                    (0..len)
                        .map(|i| (t * 17 + i * 131) as u8)
                        .collect::<Vec<_>>()
                });
                let mut expected = (0..keys.len())
                    .map(|i| if op == "skewed" { (37 * i + 11) & 1 } else { 0 })
                    .collect::<Vec<_>>();
                for (key, &g) in keys.iter().zip(&expected) {
                    db.set(key, &values[g]).unwrap();
                }
                let mut one = |index: usize| {
                    let i = (37 * index + 3) & 1023;
                    let old = db.getdel(&keys[i]).unwrap().unwrap();
                    assert_eq!(old, values[expected[i]]);
                    drop(old);
                    expected[i] ^= 1;
                    db.set(&keys[i], &values[expected[i]]).unwrap();
                };
                for i in 0..8192 {
                    one(i);
                }
                let mut samples = vec![0; batches];
                ready.wait();
                ready.wait();
                let before = sched();
                for (b, sample) in samples.iter_mut().enumerate() {
                    let position = (b >> 2) & 15;
                    for i in 0..16 {
                        let start = (i == position).then(Instant::now);
                        one(b * 16 + i);
                        if let Some(start) = start {
                            *sample = start.elapsed().as_nanos() as u64;
                        }
                    }
                }
                let after = sched();
                ready.wait();
                ready.wait();
                for (key, &g) in keys.iter().zip(&expected) {
                    assert_eq!(db.get(key).unwrap().as_deref(), Some(values[g].as_slice()));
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
