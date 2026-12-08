#[allow(dead_code)]
#[path = "impl.rs"]
mod imp;
use imp::{Index, Row, Value};
use std::hint::black_box;
use std::time::Instant;

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn pss() -> u64 {
    std::fs::read_to_string("/proc/self/smaps_rollup")
        .unwrap()
        .lines()
        .find(|l| l.starts_with("Pss:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

fn main() {
    let n = std::env::args().nth(1).unwrap().parse::<u64>().unwrap();
    let size = std::env::args().nth(2).unwrap().parse::<usize>().unwrap();
    let row = || Row {
        value: Value::from_vec(vec![10; size]),
        deadline: 0,
    };
    let zero = pss();
    let mut partitions: Vec<_> = (0..64).map(|_| Index::default()).collect();
    let start = Instant::now();
    for k in 0..n {
        let hash = mix(k);
        partitions[(hash >> 58) as usize].put(&k.to_le_bytes(), hash, row());
    }
    let load = start.elapsed().as_nanos() / n as u128;
    let live = pss();
    let start = Instant::now();
    let mut sum = 0;
    for i in 0..5 * n {
        let k = mix(i) % n;
        let h = mix(k);
        sum += u64::from(
            partitions[(h >> 58) as usize]
                .get(&k.to_le_bytes(), h)
                .unwrap()
                .value
                .bytes()[0],
        );
    }
    black_box(sum);
    let read = start.elapsed().as_nanos() / (5 * n) as u128;
    let start = Instant::now();
    let snap = black_box(partitions.clone());
    let cut = start.elapsed().as_nanos();
    let start = Instant::now();
    for i in 0..n / 4 {
        let k = mix(i) % n;
        let h = mix(k);
        black_box(partitions[(h >> 58) as usize].put(&k.to_le_bytes(), h, row()));
    }
    let write = start.elapsed().as_nanos() / (n / 4) as u128;
    let pinned = pss();
    let start = Instant::now();
    drop(snap);
    let retire = start.elapsed().as_micros();
    println!(
        "{n},{size},{load},{read},{write},{},{},{cut},{retire}",
        live - zero,
        pinned - live
    );
}
