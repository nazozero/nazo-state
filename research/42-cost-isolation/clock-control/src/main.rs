//! Fixed-work encoding component control; never a complete-engine acceptance.
#![allow(dead_code)]
#[path = "../sources/commit.rs"]
mod commit;
#[path = "../sources/journal.rs"]
mod journal;
#[path = "../sources/store.rs"]
mod store;
pub use store::{Change, DuplicateKey, EntryRef, PreparedRead, Store, SweepStats};

mod baseline_a {
    include!("../sources/baseline.rs");
    include!("../wrappers/baseline.rs");
    include!("../wrappers/decode.rs");
}
mod baseline_c {
    include!("../sources/baseline.rs");
    include!("../wrappers/baseline.rs");
    include!("../wrappers/decode.rs");
}
mod candidate_b {
    include!("../sources/candidate.rs");
    include!("../wrappers/candidate.rs");
    include!("../wrappers/decode.rs");
}

use serde_json::json;
use std::hint::black_box;
use std::io;
use std::time::{Duration, Instant};

struct Input {
    keys: [u64; 2],
    changes: [Change<Vec<u8>>; 2],
}

#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Put,
    Delete,
    Tx2,
    Ttl,
}
impl Cell {
    fn name(self) -> &'static str {
        match self {
            Self::Put => "put",
            Self::Delete => "delete",
            Self::Tx2 => "tx2",
            Self::Ttl => "ttl",
        }
    }
    fn parse(value: &str) -> Self {
        match value {
            "put" => Self::Put,
            "delete" => Self::Delete,
            "tx2" => Self::Tx2,
            "ttl" => Self::Ttl,
            _ => panic!("cell must be put/delete/tx2/ttl/all"),
        }
    }
}
type Encoder = fn(&Input) -> io::Result<Vec<u8>>;
fn encoder(label: char, cell: Cell) -> Encoder {
    match (label, cell == Cell::Tx2) {
        ('A', false) => baseline_a::research_encode_single,
        ('A', true) => baseline_a::research_encode_transaction,
        ('C', false) => baseline_c::research_encode_single,
        ('C', true) => baseline_c::research_encode_transaction,
        ('B', false) => candidate_b::research_encode_single,
        ('B', true) => candidate_b::research_encode_transaction,
        _ => unreachable!(),
    }
}
fn make_input(cell: Cell, bytes: usize) -> Input {
    let mut changes = [
        Change::set(vec![0x5a; bytes]),
        Change::set(vec![0xa5; bytes]),
    ];
    match cell {
        Cell::Delete => changes[0] = Change::Delete,
        Cell::Ttl => {
            changes[0] = Change::until(
                vec![0x5a; bytes],
                Instant::now() + Duration::from_secs(3600),
            );
        }
        _ => {}
    }
    Input {
        keys: [11, 12],
        changes,
    }
}

fn validate(cell: Cell, input: &Input, when: &str) {
    let a = encoder('A', cell)(input).unwrap();
    let b = encoder('B', cell)(input).unwrap();
    let c = encoder('C', cell)(input).unwrap();
    if cell != Cell::Ttl {
        assert_eq!(a, b, "candidate encoding bytes changed");
        assert_eq!(a, c, "A/A encoding bytes changed");
    }
    let decoded = [
        baseline_a::research_decode(&a),
        candidate_b::research_decode(&b),
        baseline_c::research_decode(&c),
    ];
    let expected_len = if cell == Cell::Tx2 { 2 } else { 1 };
    for operations in &decoded {
        assert_eq!(operations.len(), expected_len);
        for (index, (key, value, expires_at)) in operations.iter().enumerate() {
            assert_eq!(*key, input.keys[index]);
            match &input.changes[index] {
                Change::Put {
                    value: expected,
                    expires_at: deadline,
                } => {
                    assert_eq!(value.as_ref(), Some(expected));
                    assert_eq!(expires_at.is_some(), deadline.is_some());
                    if let Some(wall) = expires_at {
                        assert!(*wall > std::time::SystemTime::now());
                    }
                }
                Change::Delete => assert!(value.is_none() && expires_at.is_none()),
                Change::Keep => unreachable!(),
            }
        }
    }
    println!(
        "{}",
        json!({"kind":"validation","cell":cell.name(),"when":when,
        "equal_bytes":cell != Cell::Ttl,"logical_payloads_equal":true,
        "ttl_exact_timestamps_compared":false,"operations_per_frame":expected_len,
        "encoded_lengths":[a.len(), b.len(), c.len()]})
    );
}

fn thread_cpu_ns() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Research caller only. No unsafe code is added to the production engine.
    assert_eq!(
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut time) },
        0
    );
    (time.tv_sec as u64) * 1_000_000_000 + time.tv_nsec as u64
}

#[inline(never)]
fn run(encode: Encoder, input: &Input, operations: u64) -> (u64, u64, u64, u64) {
    let encode = black_box(encode);
    let mut bytes = 0_u64;
    let mut checksum = 0_u64;
    let start = Instant::now();
    let cpu_start = thread_cpu_ns();
    for _ in 0..operations {
        let encoded = encode(black_box(input)).unwrap();
        bytes += encoded.len() as u64;
        checksum = checksum.wrapping_add(
            encoded.len() as u64 + u64::from(encoded[0]) + u64::from(*encoded.last().unwrap()),
        );
        black_box(encoded);
    }
    let cpu_ns = thread_cpu_ns() - cpu_start;
    let wall_ns = start.elapsed().as_nanos() as u64;
    (wall_ns, cpu_ns, bytes, checksum)
}

fn main() {
    let mut operations = 500_000_u64;
    let mut rounds = 3_usize;
    let mut bytes = 64_usize;
    let mut cell_filter = "all".to_owned();
    let mut check_only = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--ops" => operations = args.next().unwrap().parse().unwrap(),
            "--rounds" => rounds = args.next().unwrap().parse().unwrap(),
            "--bytes" => bytes = args.next().unwrap().parse().unwrap(),
            "--cell" => cell_filter = args.next().unwrap(),
            "--check-only" => check_only = true,
            _ => panic!(
                "usage: clock-control [--ops N] [--rounds N] [--bytes 64|4096] [--cell all|put|delete|tx2|ttl] [--check-only]"
            ),
        }
    }
    assert!(operations > 0 && rounds > 0 && matches!(bytes, 64 | 4096));
    let cells = if cell_filter == "all" {
        vec![Cell::Put, Cell::Delete, Cell::Tx2, Cell::Ttl]
    } else {
        vec![Cell::parse(&cell_filter)]
    };
    println!(
        "{}",
        json!({"kind":"manifest","source_manifest":
        serde_json::from_str::<serde_json::Value>(include_str!("../source-manifest.json")).unwrap(),
        "operations_per_run":operations,"rounds":rounds,"value_bytes":bytes,
        "thread_cpu":true,"per_op_timing":false,"fixed_input_reused":true,
        "cost_included":"encoding plus output allocation and destruction; transaction operation Vec",
        "cost_excluded":"input preparation, hash, shard locks, callback, native publication, WAL, sync, ACK",
        "wrapper_addresses":{"A_single":encoder('A',Cell::Put) as usize,
            "C_single":encoder('C',Cell::Put) as usize,"B_single":encoder('B',Cell::Put) as usize}})
    );
    let mut completed_runs = 0;
    let mut completed_frames = 0_u64;
    for cell in cells {
        let input = make_input(cell, bytes);
        validate(cell, &input, "before");
        if check_only {
            continue;
        }
        // Fixed unmeasured warmup; no seed, count or order search.
        for label in ['A', 'C', 'B'] {
            for _ in 0..1024 {
                black_box(encoder(label, cell)(black_box(&input)).unwrap());
            }
        }
        let mut expected_totals = None;
        for round in 0..rounds {
            let schedules = if round % 2 == 0 {
                [("AA", "ACCA"), ("AB", "ABBA")]
            } else {
                [("AB", "BAAB"), ("AA", "CAAC")]
            };
            for (comparison, order) in schedules {
                for (position, label) in order.chars().enumerate() {
                    let (wall_ns, cpu_ns, encoded_bytes, checksum) =
                        run(encoder(label, cell), &input, operations);
                    if cell != Cell::Ttl {
                        assert_eq!(
                            *expected_totals.get_or_insert((encoded_bytes, checksum)),
                            (encoded_bytes, checksum),
                            "fixed-work accounting differs"
                        );
                    }
                    completed_runs += 1;
                    completed_frames += operations;
                    println!(
                        "{}",
                        json!({"kind":"measurement","cell":cell.name(),
                        "round":round,"comparison":comparison,"order":order,"position":position,
                        "label":label,"value_bytes":bytes,"operations":operations,
                        "wall_ns":wall_ns,"thread_cpu_ns":cpu_ns,
                        "cpu_window_ge_50ms":cpu_ns >= 50_000_000,
                        "cpu_ns_per_frame":cpu_ns as f64 / operations as f64,
                        "frames_per_second":operations as f64 * 1e9 / wall_ns as f64,
                        "encoded_bytes":encoded_bytes,"checksum":checksum})
                    );
                }
            }
        }
        validate(cell, &input, "after");
    }
    println!(
        "{}",
        json!({"kind":"completed","runs":completed_runs,
        "frames":completed_frames,"check_only":check_only,"ok":true})
    );
}
