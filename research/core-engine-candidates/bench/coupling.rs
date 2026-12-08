//! Linux snapshot/ownership experiment. One workload per fresh process.
use nazo_core_candidate::{Edit, Engine, Snapshot};
use std::hint::black_box;
use std::time::Instant;

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

fn key(k: usize, out: &mut [u8; 128]) -> &[u8] {
    let lengths = [5, 8, 14, 20, 31, 47, 72, 128];
    let n = lengths[k % lengths.len()];
    for (i, chunk) in out[..n].chunks_mut(8).enumerate() {
        let data = mix((k as u64) ^ ((i as u64) << 32)).to_le_bytes();
        let used = chunk.len();
        chunk.copy_from_slice(&data[..used]);
    }
    out[..4].copy_from_slice(&(k as u32).to_le_bytes());
    &out[..n]
}

fn length(large: bool, k: usize) -> usize {
    if large {
        512 * 1024
    } else {
        [8, 14, 22, 47, 96, 191, 384, 768][mix(k as u64) as usize & 7]
    }
}

fn pss() -> u64 {
    std::fs::read_to_string("/proc/self/smaps_rollup")
        .unwrap()
        .lines()
        .find(|s| s.starts_with("Pss:"))
        .unwrap()
        .split_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap()
}

fn cpu_ns() -> u64 {
    use std::os::raw::{c_int, c_long};
    #[repr(C)]
    struct Timespec {
        sec: c_long,
        nsec: c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(id: c_int, time: *mut Timespec) -> c_int;
    }
    let mut time = Timespec { sec: 0, nsec: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut time) }, 0);
    time.sec as u64 * 1_000_000_000 + time.nsec as u64
}

fn elapsed(t: Instant) -> u64 {
    t.elapsed().as_nanos() as u64
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let large = match args[1].as_str() {
        "blob" => true,
        "mixed" => false,
        _ => panic!("dataset"),
    };
    let hot = match args[2].as_str() {
        "hot" => true,
        "distributed" => false,
        _ => panic!("pattern"),
    };
    let cut_count: usize = args[3].parse().unwrap();
    assert!([0, 1, 4].contains(&cut_count));
    let rows: usize = if large { 64 } else { 131_072 };
    let per_wave: usize = if large { 256 } else { 8192 };
    let initial = pss();
    let life = Instant::now();
    let life_cpu = cpu_ns();
    let db = Engine::with_shards(128);
    let mut expected = Vec::with_capacity(rows);
    let mut key_buffer = [0u8; 128];
    for k in 0..rows {
        // Varied nonzero contents touch every value page before capture.
        let first = mix(k as u64 + 7) as u8;
        let mut v = vec![0u8; length(large, k)];
        for (i, block) in v.chunks_mut(8).enumerate() {
            let word = mix((k as u64) ^ (i as u64).rotate_left(31)).to_le_bytes();
            let used = block.len();
            block.copy_from_slice(&word[..used]);
        }
        v[0] = first;
        expected.push(first);
        db.put(key(k, &mut key_buffer), v, 0).unwrap();
    }
    let loaded = pss();
    let mut peak = loaded;
    let mut pinned: Vec<(Snapshot, Vec<(usize, u8)>)> = Vec::new();
    let mut latencies = Vec::with_capacity(4 * per_wave);
    let mut foreground = 0u64;
    let mut foreground_cpu = 0u64;
    let mut capture = 0u64;
    for wave in 0..4 {
        if wave < cut_count {
            let t = Instant::now();
            let snapshot = db.snapshot().unwrap();
            capture += elapsed(t);
            let sample = (0..16)
                .map(|i| {
                    let k = if i < 8 {
                        i
                    } else {
                        mix(i as u64 + 11) as usize & (rows - 1)
                    };
                    (k, expected[k])
                })
                .collect();
            pinned.push((snapshot, sample));
        }
        let t = Instant::now();
        let cpu = cpu_ns();
        for i in 0..per_wave {
            let operation = wave * per_wave + i;
            let row = if hot {
                if large {
                    0
                } else {
                    mix((operation & 15) as u64 + 11) as usize & (rows - 1)
                }
            } else if large {
                (i * 29 + wave * 7) & (rows - 1)
            } else {
                mix(operation as u64 + 97) as usize & (rows - 1)
            };
            let k = key(row, &mut key_buffer);
            let before = expected[row];
            let after = before.wrapping_add(1);
            // Choose one position per 8 operations without aliasing the 16-key hot cycle.
            let position = mix((operation / 8) as u64 ^ 0x5e171a) as usize & 7;
            let started = (large || (i & 7) == position).then(Instant::now);
            db.update(k, |seen| {
                let seen = seen.unwrap();
                assert_eq!(seen.value[0], before);
                assert_eq!(seen.value.len(), length(large, row));
                Ok((
                    Edit::Patch {
                        offset: 0,
                        bytes: vec![after],
                    },
                    (),
                ))
            })
            .unwrap();
            if let Some(started) = started {
                latencies.push(elapsed(started));
            }
            expected[row] = after;
        }
        foreground_cpu += cpu_ns() - cpu;
        foreground += elapsed(t);
        peak = peak.max(pss());
    }
    let retained = pss();
    assert_eq!(pinned.len(), cut_count);
    for (snapshot, sample) in &pinned {
        for &(k, byte) in sample {
            snapshot.read(key(k, &mut key_buffer), |v| assert_eq!(v.unwrap()[0], byte));
        }
    }
    for (k, &byte) in expected.iter().enumerate() {
        db.read(key(k, &mut key_buffer), |v| {
            let v = v.unwrap();
            assert_eq!(v[0], byte);
            assert_eq!(black_box(v.len()), length(large, k));
        })
        .unwrap();
    }
    let release = Instant::now();
    drop(pinned);
    let release_ns = elapsed(release);
    let released = pss();
    drop(db);
    drop(expected);
    let after_engine = pss();
    let cpu = cpu_ns() - life_cpu;
    let wall = elapsed(life);
    latencies.sort_unstable();
    let p99 = latencies[(latencies.len() * 99).div_ceil(100) - 1];
    let p999 = latencies[(latencies.len() * 999).div_ceil(1000) - 1];
    let max_ns = latencies.last().unwrap();
    println!(
        "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
        args[1],
        args[2],
        cut_count,
        rows,
        4 * per_wave,
        latencies.len(),
        p99,
        foreground,
        foreground_cpu,
        capture,
        release_ns,
        wall,
        cpu,
        initial,
        loaded,
        peak,
        retained,
        released,
        after_engine,
        p999,
        max_ns
    );
}
