//! Linux release consumer. Run the two revisions in alternating order on the same CPU.
//! Measured inputs: `batch 350000`, `batch-ttl 350000`, `single 1800000`,
//! `same-long 4000` and `short-control 4000`. Each batch contains eight reads.
//! Output: mode, operations, elapsed ns, thread CPU ns, sampled P99 ns, checksum.
//! Lifecycle appends transferred buffers (including warmup) and PSS before/after in KiB.

use nazo_state::{ByteStore, TypedStore};
use std::{
    hint::black_box,
    sync::Arc,
    time::{Duration, Instant},
};

fn cpu() -> u64 {
    std::fs::read_to_string("/proc/thread-self/schedstat")
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap()
        .parse()
        .unwrap()
}
fn measure(mode: &str, ops: usize, sample_stride: usize, mut op: impl FnMut(usize) -> u64) {
    let mut samples = Vec::with_capacity(ops.div_ceil(sample_stride));
    let mut check = 0u64;
    let start_cpu = cpu();
    let start = Instant::now();
    for i in 0..ops {
        if i % sample_stride == 0 {
            let t = Instant::now();
            check = check.wrapping_add(black_box(op(i)));
            samples.push(t.elapsed().as_nanos() as u64);
        } else {
            check = check.wrapping_add(black_box(op(i)));
        }
    }
    let elapsed = start.elapsed().as_nanos() as u64;
    let runtime = cpu() - start_cpu;
    samples.sort_unstable();
    println!(
        "{mode},{ops},{elapsed},{runtime},{},{check}",
        samples[(samples.len() * 99).div_ceil(100) - 1]
    );
}
fn reads(mode: &str, ops: usize) {
    let raw = ByteStore::new(64);
    let n = 1u64 << 20;
    let due = Instant::now() + Duration::from_secs(600);
    for i in 0..n {
        let key = i.to_le_bytes();
        raw.put(
            &key,
            &key,
            (mode == "batch-ttl" && i % 29 == 0).then_some(due),
        )
        .unwrap();
    }
    let mut rng = 0x7f4a7c1556d329a5u64;
    let mut key = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng & (n - 1)).to_le_bytes()
    };
    if mode == "single" {
        measure(mode, ops, 32, |_| {
            let k = key();
            raw.read(&k, |v| u64::from_le_bytes(v.unwrap().try_into().unwrap()))
        });
    } else {
        measure(mode, ops, 16, |_| {
            let keys: [_; 8] = std::array::from_fn(|_| key());
            raw.read_many_dyn(&keys.each_ref().map(|k| k.as_slice()), |vs| {
                vs.iter()
                    .map(|v| u64::from_le_bytes(v.unwrap().try_into().unwrap()))
                    .sum()
            })
            .unwrap()
        })
    }
}

fn pss() -> u64 {
    let smaps = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    smaps
        .lines()
        .find(|s| s.starts_with("Pss:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}
fn lifecycle(mode: &str, ops: usize) {
    let source: &[u8] = match mode {
        "same-long" => b"collection-key-for-source",
        "short-control" => b"source",
        _ => panic!(),
    };
    let target = b"collection-key-for-target";
    let db = Arc::new(ByteStore::new(64));
    let typed = TypedStore::<[u8], Vec<u8>>::from_bytes(db.clone());
    let size = 512 * 1024;
    let mut refill = vec![0x75; size];
    db.set(source, &refill);
    db.set(target, &vec![0x9e; size]);
    let mut samples = Vec::with_capacity(ops);
    let mut sum = 0u64;
    let mut transfers = 0;
    let mut run = |i: usize| {
        let mut value = db.take(source).unwrap();
        assert_eq!(
            value.capacity() - value.len(),
            if source.len() == target.len() {
                target.len()
            } else {
                0
            }
        );
        let previous = value.as_ptr();
        value[0] = value[0].wrapping_add(1);
        let pos = 1 + i % (size - 2);
        value[pos] ^= 0x32;
        let expected = value[pos];
        typed.set_owned(target, black_box(value)).unwrap();
        db.read(target, |v| {
            let dst = v.unwrap();
            assert_eq!(dst[pos], expected);
            transfers += usize::from(dst.as_ptr() == previous);
            sum += u64::from(dst[0]) + u64::from(dst[pos]) + u64::from(dst[size - 1]);
        });
        refill[0] = i as u8;
        refill[size - 1] = !i as u8;
        db.set(source, black_box(&refill));
    };
    for i in 0..128 {
        run(i);
    }
    let before = pss();
    let start_cpu = cpu();
    let start = Instant::now();
    for i in 0..ops {
        let t = Instant::now();
        run(i);
        samples.push(t.elapsed().as_nanos() as u64);
    }
    let wall = start.elapsed().as_nanos();
    let cost = cpu() - start_cpu;
    let after = pss();
    let got = db.take(source).unwrap();
    assert_eq!(got, refill);
    let mut expected = refill;
    expected[0] = (ops - 2) as u8;
    expected[size - 1] = !(ops - 2) as u8;
    expected[0] = expected[0].wrapping_add(1);
    expected[1 + (ops - 1) % (size - 2)] ^= 0x32;
    assert_eq!(db.take(target).unwrap(), expected);
    samples.sort_unstable();
    println!(
        "{mode},{ops},{wall},{cost},{},{sum},{transfers},{before},{after}",
        samples[(samples.len() * 99).div_ceil(100) - 1]
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let mode = args.next().expect("expected benchmark mode");
    let ops: usize = args
        .next()
        .expect("expected operation count")
        .parse()
        .unwrap();
    assert!(args.next().is_none());
    match mode.as_str() {
        "batch" | "batch-ttl" | "single" if ops > 0 => reads(&mode, ops),
        "same-long" | "short-control" if ops >= 2 => lifecycle(&mode, ops),
        _ => panic!("invalid mode or operation count"),
    }
}
