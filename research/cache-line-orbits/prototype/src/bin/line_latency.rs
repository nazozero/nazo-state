//! Safe Rust timing calibration for dependent versus independent 64-byte lines.
//! This measures elapsed ns/load, not cache misses, core cycles or cache residency.
#![forbid(unsafe_code)]

use std::hint::black_box;
use std::time::Instant;

#[repr(C, align(64))]
#[derive(Clone)]
struct Cell {
    next: usize,
    _padding: [u8; 56],
}

fn random(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_add(0x9e3779b97f4a7c15);
    let mut value = *seed;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn dependent(cells: &[Cell], loads: usize) -> u64 {
    let mut current = 0;
    let mut checksum = 0_u64;
    for _ in 0..loads {
        current = cells[current].next;
        checksum = checksum.wrapping_add(current as u64);
    }
    black_box(checksum)
}

fn independent(cells: &[Cell], order: &[usize], cycles: usize) -> u64 {
    let mut checksum = 0_u64;
    for _ in 0..cycles {
        // Successive address calculations do not depend on a previous cell load.
        for &index in order {
            checksum = checksum.wrapping_add(cells[index].next as u64);
        }
    }
    black_box(checksum)
}

fn main() {
    assert_eq!(std::mem::size_of::<Cell>(), 64);
    assert_eq!(std::mem::align_of::<Cell>(), 64);
    let mut sizes = vec![4096_usize, 32768, 1_048_576, 16_777_216, 536_870_912];
    let mut rounds = 3_usize;
    let mut loads = 4_194_304_usize;
    let mut args = std::env::args().skip(1);
    while let Some(option) = args.next() {
        if option == "--help" {
            eprintln!(
                "line_latency --bytes 4096,32768,1048576,16777216,536870912 --rounds 3 --loads 4194304"
            );
            return;
        }
        let value = args.next().expect("missing option value");
        match option.as_str() {
            "--bytes" => {
                sizes = value
                    .split(',')
                    .map(|x| x.parse().expect("byte size"))
                    .collect()
            }
            "--rounds" => rounds = value.parse().expect("round count"),
            "--loads" => loads = value.parse().expect("load count"),
            _ => panic!("unknown option {option}"),
        }
    }
    assert!(rounds > 0 && loads > 0);
    println!(
        "cell_bytes,external_order_bytes,mode,round,loads,elapsed_ns,ns_per_load,checksum,expected_checksum"
    );
    for bytes in sizes {
        assert!(bytes >= 64 && bytes % 64 == 0);
        let n = bytes / 64;
        let cycles = loads.div_ceil(n);
        let actual_loads = cycles * n;
        let mut seed = 0x34b20261129_u64 ^ bytes as u64;
        let mut order: Vec<_> = (0..n).collect();
        for index in (1..n).rev() {
            let other = random(&mut seed) as usize % (index + 1);
            order.swap(index, other);
        }
        let mut cells = vec![
            Cell {
                next: 0,
                _padding: [0; 56]
            };
            n
        ];
        for index in 0..n {
            cells[order[index]].next = order[(index + 1) % n];
        }
        let expected = (n as u64).wrapping_mul(n as u64 - 1) / 2;
        let expected = expected.wrapping_mul(cycles as u64);
        // One full dependent cycle establishes that every line is touched.
        black_box(dependent(&cells, n));
        for round in 0..rounds {
            for offset in 0..2 {
                let mode = (round + offset) % 2;
                let start = Instant::now();
                let checksum = if mode == 0 {
                    dependent(black_box(&cells), actual_loads)
                } else {
                    independent(black_box(&cells), black_box(&order), cycles)
                };
                let elapsed = start.elapsed().as_nanos();
                assert_eq!(checksum, expected);
                println!(
                    "{bytes},{},{},{round},{actual_loads},{elapsed},{:.6},{checksum},{expected}",
                    order.len() * std::mem::size_of::<usize>(),
                    if mode == 0 {
                        "dependent"
                    } else {
                        "independent"
                    },
                    elapsed as f64 / actual_loads as f64
                );
            }
        }
    }
}
