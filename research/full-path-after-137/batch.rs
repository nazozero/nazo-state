// Run as a release example in each checkout. Input values and snapshots are verified.
use nazo_state::ByteStore;
use std::{hint::black_box, time::{Duration, Instant}};

fn main() {
    let mode = std::env::args().nth(1).unwrap();
    let n: usize = std::env::args().nth(2).unwrap().parse().unwrap();
    let shards: usize = std::env::args().nth(3).unwrap().parse().unwrap();
    let shape = std::env::args().nth(4).unwrap();
    let rounds: usize = std::env::args().nth(5).unwrap().parse().unwrap();
    let store = ByteStore::new(shards);
    let keys: Vec<_> = (0..n).map(|i| {
        let mut key = (i as u64).to_le_bytes().to_vec();
        if shape == "long" { key.resize(32, 77); }
        key
    }).collect();
    let refs: Vec<_> = keys.iter().map(Vec::as_slice).collect();
    let value = vec![23; if shape == "heap" { 96 } else { 8 }];
    let expiry = (shape == "ttl").then(|| Instant::now() + Duration::from_secs(3600));
    if mode != "miss" {
        for key in &keys { store.put(key, &value, expiry).unwrap(); }
    }
    let mut latency = Vec::with_capacity(rounds.div_ceil(64));
    let start = Instant::now();
    for i in 0..rounds {
        let stamp = (i % 64 == 0).then(Instant::now);
        match mode.as_str() {
            "get" => store.read_many_dyn(black_box(&refs), |values| {
                assert_eq!(values.len(), n);
                for bytes in values { assert_eq!(bytes.unwrap(), value); }
            }).unwrap(),
            "miss" => assert_eq!(store.remove_many_borrowed(black_box(&refs)).unwrap(), 0),
            "cycle" => {
                assert_eq!(store.remove_many_borrowed(black_box(&refs)).unwrap(), n);
                for key in &keys { store.put(key, &value, expiry).unwrap(); }
            }
            _ => panic!("unknown mode"),
        }
        if let Some(stamp) = stamp { latency.push(stamp.elapsed().as_nanos() as u64); }
    }
    let elapsed = start.elapsed().as_nanos();
    latency.sort_unstable();
    let p = |q:usize| latency[(latency.len()*q).div_ceil(1000)-1];
    println!("{},{},{},{},{}", elapsed, p(500), p(990), p(999), latency.len());
}
