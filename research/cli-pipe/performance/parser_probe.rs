#![allow(dead_code)]
extern crate self as nazo_state;
pub const MAX_READ_KEYS: usize = 64;
#[path = "/work/pipe80/baseline/crates/nazo-state-server/src/resp.rs"]
mod baseline;
#[path = "/work/pipe80/candidate/crates/nazo-state-server/src/resp.rs"]
mod candidate;
use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

const BATCH: usize = 32;
const BATCHES: usize = 100_000;
const WARM: usize = 1024;
static ALLOC: AtomicU64 = AtomicU64::new(0);
static FREE: AtomicU64 = AtomicU64::new(0);
static REALLOC: AtomicU64 = AtomicU64::new(0);
static REQUESTED: AtomicU64 = AtomicU64::new(0);

struct Counting;
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, plan: Layout) -> *mut u8 {
        ALLOC.fetch_add(1, Relaxed);
        REQUESTED.fetch_add(plan.size() as u64, Relaxed);
        unsafe { System.alloc(plan) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, plan: Layout) {
        FREE.fetch_add(1, Relaxed);
        unsafe { System.dealloc(ptr, plan) }
    }
    unsafe fn realloc(&self, ptr: *mut u8, plan: Layout, size: usize) -> *mut u8 {
        REALLOC.fetch_add(1, Relaxed);
        REQUESTED.fetch_add(size as u64, Relaxed);
        unsafe { System.realloc(ptr, plan, size) }
    }
}
#[global_allocator]
static HEAP: Counting = Counting;

#[repr(C)]
struct Timespec { s: i64, ns: i64 }
unsafe extern "C" { fn clock_gettime(clock: i32, out: *mut Timespec) -> i32; }
fn cpu() -> u64 {
    let mut out = Timespec { s: 0, ns: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut out) }, 0);
    (out.s * 1_000_000_000 + out.ns) as u64
}
fn stats() -> [u64; 4] {
    [ALLOC.load(Relaxed), FREE.load(Relaxed), REALLOC.load(Relaxed), REQUESTED.load(Relaxed)]
}
fn memory() -> (usize, usize) {
    let proc = std::fs::read_to_string("/proc/self/smaps_rollup").unwrap();
    let value = |k| {
        proc.lines().find_map(|x| x.strip_prefix(k)).unwrap()
            .split_whitespace().next().unwrap().parse().unwrap()
    };
    (value("Rss:"), value("Pss:"))
}
fn workload() -> Vec<u8> {
    use std::io::Write;
    let mut wire = Vec::new();
    for i in 0..BATCH {
        let variant = i % 3;
        let verb = match variant {
            0 => b"GET".as_slice(),
            1 => b"SET".as_slice(),
            _ => b"EXISTS".as_slice(),
        };
        let mut key = *b"key-binary------";
        key[3] = 0;
        key[4] = i as u8;
        let mut value = [0x37; 64];
        value[3] = b'\r';
        value[4] = b'\n';
        value[5] = i as u8;
        let mut args = vec![verb, &key[..]];
        if variant == 1 {
            args.push(&value);
        }
        write!(wire, "*{}\r\n", args.len()).unwrap();
        for arg in args {
            write!(wire, "{}{}\r\n", '$', arg.len()).unwrap();
            wire.extend_from_slice(arg);
            wire.extend_from_slice(b"\r\n");
        }
    }
    wire
}
fn outside_timed_checks(wire: &[u8]) {
    let original = wire.as_ptr() as usize..(wire.as_ptr() as usize + wire.len());
    let mut a = baseline::Decoder::default();
    let mut b = candidate::Decoder::default();
    for _ in 0..BATCH {
        let ea = a.parse(wire).unwrap().unwrap();
        let candidate::Frame::Command(eb) = b.parse(wire).unwrap().unwrap() else {
            panic!("unexpected empty line");
        };
        assert_eq!(ea, eb);
        let aa = a.command(wire);
        let bb = b.command(wire);
        assert_eq!(aa.len(), bb.len());
        for i in 0..aa.len() {
            let av = aa.at(i);
            let bv = bb.at(i);
            assert_eq!(av, bv);
            assert_eq!(av.as_ptr(), bv.as_ptr());
            assert!(original.contains(&(av.as_ptr() as usize)));
            assert!(av.as_ptr() as usize + av.len() <= original.end);
        }
        a.consumed(ea);
        b.consumed(eb);
    }
    assert_eq!(a.start, wire.len());
    assert_eq!(b.start, wire.len());
    let mut b = candidate::Decoder::default();
    assert!(matches!(b.parse(b"\r"), Ok(None)));
    assert!(matches!(b.parse(b"\r\n"), Ok(Some(candidate::Frame::EmptyLine(2)))));
}
fn base_loop(d: &mut baseline::Decoder, bytes: &[u8]) -> usize {
    for _ in 0..BATCH {
        let end = d.parse(bytes).unwrap().unwrap();
        black_box(d.command(bytes).at(0));
        d.consumed(end);
    }
    let end = d.start;
    d.consumed(0);
    end
}
fn cand_loop(d: &mut candidate::Decoder, bytes: &[u8]) -> usize {
    for _ in 0..BATCH {
        let candidate::Frame::Command(end) = d.parse(bytes).unwrap().unwrap() else {
            panic!("unexpected empty line");
        };
        black_box(d.command(bytes).at(0));
        d.consumed(end);
    }
    let end = d.start;
    d.consumed(0);
    end
}
fn bench<F: FnMut(&[u8]) -> usize>(arm: &str, observe: bool, mut run: F, wire: &[u8]) {
    for _ in 0..WARM {
        assert_eq!(black_box(run(black_box(wire))), wire.len());
    }
    let mut samples = if observe { vec![0u64; BATCHES] } else { Vec::new() };
    let allocation0 = stats();
    let cpu0 = cpu();
    let begin = Instant::now();
    if observe {
        for sample in &mut samples {
            let at = Instant::now();
            black_box(run(black_box(wire)));
            *sample = at.elapsed().as_nanos() as u64;
        }
    } else {
        for _ in 0..BATCHES {
            black_box(run(black_box(wire)));
        }
    }
    let wall = begin.elapsed().as_nanos();
    let cp = cpu() - cpu0;
    let allocation1 = stats();
    let diff: [u64; 4] = std::array::from_fn(|i| allocation1[i] - allocation0[i]);
    let (rss, pss) = memory();
    samples.sort_unstable();
    let q = |k| {
        if observe { format!("{}", samples[BATCHES * k / 1000 - 1]) } else { "null".to_string() }
    };
    println!(
        "{{\"arm\":\"{arm}\",\"latency\":{observe},\"ops\":{},\"wall_ns\":{wall},\"cpu_ns\":{cp},\"endpoint_rss_kib\":{rss},\"endpoint_pss_kib\":{pss},\"batch_samples\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},\"allocator_calls\":{},\"allocator_frees\":{},\"allocator_reallocs\":{},\"requested_allocator_bytes\":{},\"alias_validation\":true,\"baseline_parse_return_bytes\":{},\"candidate_parse_return_bytes\":{}}}",
        BATCH * BATCHES, samples.len(), q(950), q(990), q(999),
        diff[0], diff[1], diff[2], diff[3],
        std::mem::size_of::<Result<Option<usize>, &'static str>>(),
        std::mem::size_of::<Result<Option<candidate::Frame>, &'static str>>(),
    );
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(args.len(), 3);
    let observe = match args[2].as_str() {
        "throughput" => false,
        "latency" => true,
        _ => panic!("unknown observe mode"),
    };
    let bytes = workload();
    outside_timed_checks(&bytes);
    match args[1].as_str() {
        "baseline" => {
            let mut decoder = baseline::Decoder::default();
            bench("baseline", observe, |b| base_loop(&mut decoder, b), &bytes)
        }
        "candidate" => {
            let mut decoder = candidate::Decoder::default();
            bench("candidate", observe, |b| cand_loop(&mut decoder, b), &bytes)
        }
        _ => panic!("unknown parser"),
    }
}

