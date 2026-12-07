//! Linux. Each round alternates both public APIs in one process and on one WAL.
use nazo_state::{Change, PersistentStore, WriteStore};
use std::{env, path::Path, time::Instant};

fn cpu_ns() -> u64 {
    let mut stamp = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut stamp) },
        0
    );
    stamp.tv_sec as u64 * 1_000_000_000 + stamp.tv_nsec as u64
}

#[derive(Default)]
struct Samples {
    wall: u128,
    cpu: u64,
    reused: usize,
    take: Vec<u128>,
}

fn measure<const SYNC: bool>(dir: &Path, take_first: bool, width: usize, n: usize) {
    drop(WriteStore::open(dir).unwrap());
    let db = PersistentStore::<SYNC>::open_with_shards(dir, 8).unwrap();
    let mut value = vec![211; width];
    let mut samples = [Samples::default(), Samples::default()];
    for sample in &mut samples {
        sample.take.reserve(n * 6);
    }
    for block in 0..12 {
        let take = matches!(block % 4, 0 | 3) == take_first;
        let sample = &mut samples[usize::from(take)];
        let before = cpu_ns();
        let start = Instant::now();
        for i in 0..n {
            value[..8].copy_from_slice(&((block * n + i) as u64).to_le_bytes());
            db.put(b"live-key", &value, None).unwrap();
            let mut predecessor = std::ptr::null();
            let matches = |v: &[u8]| v.starts_with(&value[..8]);
            let now = Instant::now();
            let returned = if take {
                db.try_take(b"live-key", |v| {
                    predecessor = v.as_ptr();
                    if matches(v) {
                        Ok(())
                    } else {
                        Err(std::io::Error::other("unexpected predecessor"))
                    }
                })
            } else {
                db.update(b"live-key", |entry| match entry {
                    Some(e) if matches(e.value) => {
                        predecessor = e.value.as_ptr();
                        (Change::Delete, Some(e.value.to_vec()))
                    }
                    _ => (Change::Keep, None),
                })
            }
            .unwrap()
            .unwrap();
            sample.take.push(now.elapsed().as_nanos());
            sample.reused += usize::from(returned.as_ptr() == predecessor);
            assert_eq!(returned, value);
        }
        sample.wall += start.elapsed().as_nanos();
        sample.cpu += cpu_ns() - before;
    }
    drop(db);
    WriteStore::open(dir)
        .unwrap()
        .read(b"live-key", |v| assert!(v.is_none()))
        .unwrap();
    for (arm, mut sample) in ["A", "B"].into_iter().zip(samples) {
        sample.take.sort_unstable();
        let count = sample.take.len();
        println!(
            "{arm},{},{},{},{},{}",
            count,
            count as f64 * 1e9 / sample.wall as f64,
            sample.cpu as f64 / count as f64,
            sample.take[(99 * count).div_ceil(100) - 1],
            sample.reused
        );
    }
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let dir = Path::new(&args[1]);
    let take_first = args[3] == "B";
    let width = args[4].parse().unwrap();
    let n = args[5].parse().unwrap();
    if args[2] == "sync" {
        measure::<true>(dir, take_first, width, n);
    } else {
        measure::<false>(dir, take_first, width, n);
    }
}
