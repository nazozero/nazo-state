//! Used by cost.py. Measures only resident input -> canonical bytes and back.
#[path = "../src/format.rs"]
mod format;

use format::{Bucket, Cell, decode, encode};
use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::Instant;

const SCHEMA: u64 = 321;

fn image(id: u32, n: u32, value_bytes: usize) -> Bucket {
    let entries: BTreeMap<_, _> = (0..n)
        .map(|i| {
            let key = (u64::from(id) << 32 | u64::from(i)).to_be_bytes().to_vec();
            let value = vec![i.to_le_bytes()[0]; value_bytes];
            (
                key,
                Cell {
                    value,
                    expiry: None,
                },
            )
        })
        .collect();
    Bucket {
        id,
        generation: 1,
        entries,
    }
}

fn rss_kib(field: &str) -> Option<u64> {
    std::fs::read_to_string("/proc/self/status")
        .ok()?
        .lines()
        .find_map(|line| {
            line.strip_prefix(field)?
                .split_whitespace()
                .next()?
                .parse()
                .ok()
        })
}

fn distribution(name: &str, samples: &mut [u64]) {
    samples.sort_unstable();
    let rank = |k: usize| samples[(samples.len() * k).div_ceil(1000) - 1];
    println!(
        "{name} {} {} {} {} {}",
        rank(500),
        rank(950),
        rank(990),
        rank(999),
        rank(1000)
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let case = args.next().unwrap_or_else(|| "sparse".into());
    let n: usize = args
        .next()
        .map_or(5000, |s| s.parse().expect("numeric sample count"));
    assert!(n >= 1000);
    let buckets = match case.as_str() {
        "sparse" => vec![image(0, 1, 32)],
        "dense" => vec![image(0, 256, 32)],
        "mixed" => vec![image(0, 64, 4096), image(1, 1, 32)],
        _ => panic!("unknown case"),
    };
    let raw = encode(SCHEMA, &buckets).unwrap();
    assert_eq!(
        raw.len() as u64,
        format::OBJECT_OVERHEAD + buckets.iter().map(format::bucket_wire_len).sum::<u64>()
    );
    assert_eq!(decode(SCHEMA, &raw).unwrap(), buckets);
    let pair = || {
        let start = Instant::now();
        drop(black_box(encode(SCHEMA, black_box(&buckets)).unwrap()));
        let middle = Instant::now();
        drop(black_box(decode(SCHEMA, black_box(&raw)).unwrap()));
        let end = Instant::now();
        (
            (middle - start).as_nanos() as u64,
            (end - middle).as_nanos() as u64,
        )
    };
    let mut enc = Vec::with_capacity(n);
    let mut dec = Vec::with_capacity(n);
    for _ in 0..100 {
        black_box(pair());
    }
    println!("image_bytes {}", raw.len());
    println!("warm_rss_kib {}", rss_kib("VmRSS:").unwrap());
    for _ in 0..n {
        let (e, d) = pair();
        enc.push(e);
        dec.push(d);
    }
    println!("sample_rss_kib {}", rss_kib("VmRSS:").unwrap());
    println!("peak_rss_kib {}", rss_kib("VmHWM:").unwrap());
    distribution("encode_ns", &mut enc);
    distribution("decode_ns", &mut dec);
}
