mod pages;
use nazo_state::ByteStore;
use pages::Pages;
use std::{borrow::Cow, sync::Barrier, thread, time::Instant};

trait Writer: Sync {
    fn put_word(&self, key: &[u8; 8], value: &[u8; 8]);
    fn get_word(&self, key: &[u8; 8]) -> u64;
}
impl Writer for ByteStore {
    fn put_word(&self, key: &[u8; 8], value: &[u8; 8]) {
        self.set(key, value);
    }
    fn get_word(&self, key: &[u8; 8]) -> u64 {
        self.read(key, |v| u64::from_le_bytes(v.unwrap().try_into().unwrap()))
    }
}
impl Writer for Pages {
    fn put_word(&self, key: &[u8; 8], value: &[u8; 8]) {
        self.put(key, Cow::Borrowed(value), None);
    }
    fn get_word(&self, key: &[u8; 8]) -> u64 {
        self.read(key, |v| u64::from_le_bytes(v.unwrap().try_into().unwrap()))
    }
}
fn run(db: impl Writer, grouped: bool, n: usize) {
    let key = |worker: usize, i: usize| {
        ((if grouped { worker * 16 } else { worker * 4096 }) + (i % 16)) as u64
    };
    for w in 0..4 {
        for i in 0..16 {
            db.put_word(&key(w, i).to_le_bytes(), &0u64.to_le_bytes());
        }
    }
    let gate = Barrier::new(5);
    let (elapsed, mut timings) = thread::scope(|s| {
        let threads: Vec<_> = (0..4)
            .map(|w| {
                let db = &db;
                let gate = &gate;
                s.spawn(move || {
                    let mut times = Vec::with_capacity(n.div_ceil(128));
                    gate.wait();
                    for i in 0..n {
                        let k = key(w, i).to_le_bytes();
                        let v = (i as u64).to_le_bytes();
                        if i % 128 == 0 {
                            let started = Instant::now();
                            db.put_word(&k, &v);
                            times.push(started.elapsed().as_nanos());
                        } else {
                            db.put_word(&k, &v);
                        }
                    }
                    times
                })
            })
            .collect();
        let start = Instant::now();
        gate.wait();
        let mut times = Vec::new();
        for th in threads {
            times.extend(th.join().unwrap());
        }
        (start.elapsed().as_nanos(), times)
    });
    for w in 0..4 {
        for i in 0..16 {
            assert_eq!(db.get_word(&key(w, i).to_le_bytes()), (n - 16 + i) as u64);
        }
    }
    timings.sort_unstable();
    println!(
        "four_writers,{},{},{},{}",
        4 * n,
        elapsed,
        timings[(timings.len() * 99).div_ceil(100) - 1],
        timings.len()
    );
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let grouped = args[2] == "cluster";
    if args[1] == "page" {
        run(Pages::new(256), grouped, 262144);
    } else {
        run(ByteStore::new(256), grouped, 262144);
    }
}
