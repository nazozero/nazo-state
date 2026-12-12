use nazo_state::{ByteStore, native::Native};
use std::{hint::black_box, sync::Barrier, time::Instant};
fn main() {
    let a = std::env::args().collect::<Vec<_>>();
    let (layer, op) = (&a[1], &a[2]);
    let n: usize = a[3].parse().unwrap();
    let db = ByteStore::new(nazo_state::default_shard_count());
    if std::env::var_os("LRU").is_some() {
        db.configure_access(nazo_state::AccessConfig { mode: nazo_state::AccessMode::Lru, lfu_log_factor:10, lfu_decay_minutes:1 }).unwrap();
    }
    let sync = Barrier::new(n + 1);
    let ops = 2048 * 1024;
    std::thread::scope(|s| {
        for id in 0..n {
            let (db, sync) = (&db, &sync);
            s.spawn(move || {
                let nat = Native::new(db);
                let keys: Vec<_> = (0..256).map(|i| format!("u{id:03}:key:{i:06}")).collect();
                let vals = [[b'x'; 64], [b'y'; 64]];
                for k in &keys {
                    nat.set(k.as_bytes(), &vals[0]).unwrap();
                }
                let run = |i: usize| {
                    let k = black_box(keys[(i * 197 + 7) % 256].as_bytes());
                    let v = black_box(&vals[(i / 256 + 1) % 2]);
                    match (layer.as_str(), op.as_str()) {
                        ("byte", "set") => db.set(k, v),
                        ("native", "set") => nat.set(k, v).unwrap(),
                        ("native", "get") => {
                            nat.read(k, |b| assert_eq!(b.unwrap(), vals[0])).unwrap()
                        }
                        ("byte", "get") => db.read(k, |b| assert_eq!(b.unwrap(), vals[0])),
                        _ => panic!(),
                    }
                };
                for i in 0..32768 {
                    run(i);
                }
                let mut times = Vec::with_capacity(ops / 64);
                sync.wait();
                for i in 0..ops / 64 {
                    let t = Instant::now();
                    for j in 0..64 {
                        run(i * 64 + j);
                    }
                    times.push(t.elapsed().as_nanos() as u64);
                }
                sync.wait();
                sync.wait();
                times.sort_unstable();
                eprintln!("{}", times[times.len() * 99 / 100 - 1]);
                for k in &keys {
                    nat.read(k.as_bytes(), |v| assert_eq!(v.unwrap(), vals[0]))
                        .unwrap();
                }
            });
        }
        println!("ready");
        gate();
        let t = Instant::now();
        sync.wait();
        sync.wait();
        println!("{}", t.elapsed().as_nanos());
        gate();
        sync.wait();
    });
}
fn gate() {
    assert!(std::io::stdin().read_line(&mut String::new()).unwrap() > 0);
}
