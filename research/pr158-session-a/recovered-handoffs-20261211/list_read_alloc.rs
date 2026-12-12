//! Fixed-work Native list-read allocation observations, not a timing benchmark.
//! Only this executable wraps System; the measured library is unchanged.
use nazo_state::{ByteStore, native::Native};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    hint::black_box,
    io,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

#[repr(usize)]
#[derive(Clone, Copy)]
enum Metric {
    AllocCalls,
    AllocBytes,
    ZeroedCalls,
    ZeroedBytes,
    ReallocCalls,
    ReallocOldBytes,
    ReallocBytes,
    DeallocCalls,
    DeallocBytes,
    Failures,
}
const NAMES: [&str; 10] = [
    "alloc_calls",
    "alloc_requested_bytes",
    "alloc_zeroed_calls",
    "alloc_zeroed_requested_bytes",
    "realloc_calls",
    "realloc_old_bytes",
    "realloc_requested_bytes",
    "dealloc_calls",
    "deallocated_bytes",
    "allocation_failures",
];
static COUNTING: AtomicBool = AtomicBool::new(false);
static COUNTERS: [AtomicU64; NAMES.len()] = [const { AtomicU64::new(0) }; NAMES.len()];

fn add(metric: Metric, n: usize) {
    COUNTERS[metric as usize].fetch_add(n as u64, Ordering::Relaxed);
}
fn allocation(call: Metric, bytes: Metric, size: usize, result: *mut u8) {
    add(call, 1);
    add(bytes, size);
    if result.is_null() {
        add(Metric::Failures, 1);
    }
}
struct CountingSystem;
unsafe impl GlobalAlloc for CountingSystem {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let enabled = COUNTING.load(Ordering::Relaxed);
        let result = unsafe { System.alloc(layout) };
        if enabled {
            allocation(
                Metric::AllocCalls,
                Metric::AllocBytes,
                layout.size(),
                result,
            );
        }
        result
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let enabled = COUNTING.load(Ordering::Relaxed);
        let result = unsafe { System.alloc_zeroed(layout) };
        if enabled {
            allocation(
                Metric::ZeroedCalls,
                Metric::ZeroedBytes,
                layout.size(),
                result,
            );
        }
        result
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let enabled = COUNTING.load(Ordering::Relaxed);
        let result = unsafe { System.realloc(pointer, layout, size) };
        if enabled {
            allocation(Metric::ReallocCalls, Metric::ReallocBytes, size, result);
            add(Metric::ReallocOldBytes, layout.size());
        }
        result
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        if COUNTING.load(Ordering::Relaxed) {
            add(Metric::DeallocCalls, 1);
            add(Metric::DeallocBytes, layout.size());
        }
        unsafe { System.dealloc(pointer, layout) };
    }
}
#[global_allocator]
static ALLOCATOR: CountingSystem = CountingSystem;

struct Counting;
impl Drop for Counting {
    fn drop(&mut self) {
        COUNTING.store(false, Ordering::Relaxed);
    }
}
fn count(operations: usize, mut run: impl FnMut() -> io::Result<()>) -> io::Result<[u64; 10]> {
    assert!(!COUNTING.load(Ordering::Relaxed));
    for counter in &COUNTERS {
        counter.store(0, Ordering::Relaxed);
    }
    COUNTING.store(true, Ordering::Relaxed);
    let counting = Counting;
    for _ in 0..operations {
        run()?;
    }
    drop(counting);
    Ok(std::array::from_fn(|i| COUNTERS[i].load(Ordering::Relaxed)))
}

const KEY: &[u8] = b"allocation-list";
const MISSING: &[u8] = b"allocation-missing";
#[derive(Clone, Copy)]
enum Api {
    Lindex,
    Visit,
}
struct Case {
    name: &'static str,
    api: Api,
    key: &'static [u8],
    index: i64,
    expected: Option<usize>,
}
const CASES: [Case; 12] = [
    Case {
        name: "lindex_first",
        api: Api::Lindex,
        key: KEY,
        index: 0,
        expected: Some(0),
    },
    Case {
        name: "lindex_last",
        api: Api::Lindex,
        key: KEY,
        index: -1,
        expected: Some(3),
    },
    Case {
        name: "visit_first",
        api: Api::Visit,
        key: KEY,
        index: 0,
        expected: Some(0),
    },
    Case {
        name: "visit_last",
        api: Api::Visit,
        key: KEY,
        index: -1,
        expected: Some(3),
    },
    Case {
        name: "lindex_missing_first",
        api: Api::Lindex,
        key: MISSING,
        index: 0,
        expected: None,
    },
    Case {
        name: "lindex_missing_last",
        api: Api::Lindex,
        key: MISSING,
        index: -1,
        expected: None,
    },
    Case {
        name: "visit_missing_first",
        api: Api::Visit,
        key: MISSING,
        index: 0,
        expected: None,
    },
    Case {
        name: "visit_missing_last",
        api: Api::Visit,
        key: MISSING,
        index: -1,
        expected: None,
    },
    Case {
        name: "lindex_after_end",
        api: Api::Lindex,
        key: KEY,
        index: 4,
        expected: None,
    },
    Case {
        name: "lindex_before_start",
        api: Api::Lindex,
        key: KEY,
        index: -5,
        expected: None,
    },
    Case {
        name: "visit_after_end",
        api: Api::Visit,
        key: KEY,
        index: 4,
        expected: None,
    },
    Case {
        name: "visit_before_start",
        api: Api::Visit,
        key: KEY,
        index: -5,
        expected: None,
    },
];

fn operation(native: &Native<&ByteStore>, case: &Case, expected: Option<&[u8]>) -> io::Result<()> {
    let native = black_box(native);
    let key = black_box(case.key);
    let index = black_box(case.index);
    match case.api {
        Api::Lindex => {
            let result = native.lindex(key, index)?;
            black_box(&result);
            // Some(empty) is deliberately distinct from a missing element.
            assert_eq!(result.as_deref(), expected);
            // Include destruction of every owned reply in the counting window.
            drop(result);
        }
        Api::Visit => {
            let mut calls = 0;
            let visited = native.visit_lrange(key, index, index, |value| {
                assert_eq!(Some(black_box(value)), expected);
                calls += 1;
                Ok(())
            })?;
            assert_eq!(calls, usize::from(expected.is_some()));
            assert_eq!(visited, calls);
        }
    }
    Ok(())
}
fn check(native: &Native<&ByteStore>, expected: &[&[u8]; 4]) -> io::Result<()> {
    assert!(!COUNTING.load(Ordering::Relaxed));
    assert_eq!(native.llen(KEY)?, expected.len());
    let actual = native.lrange(KEY, 0, -1)?;
    assert_eq!(actual.len(), expected.len());
    for (value, expected) in actual.iter().zip(expected) {
        assert_eq!(value.as_slice(), *expected);
    }
    assert!(native.lindex(MISSING, 0)?.is_none());
    Ok(())
}
fn fixture(width: usize, rotated: bool, operations: usize, warmup: usize) -> io::Result<()> {
    let store = ByteStore::new(4);
    let native = Native::new(&store);
    let values: [Vec<u8>; 4] = std::array::from_fn(|i| vec![b'a' + i as u8; width]);
    let mut expected = values.each_ref().map(Vec::as_slice);
    assert_eq!(native.rpush(KEY, &expected)?, expected.len());
    if rotated {
        let popped = native.lpop(KEY)?.expect("existing first element");
        assert_eq!(popped.as_slice(), expected[0]);
        assert_eq!(native.rpush(KEY, &[popped.as_slice()])?, expected.len());
        // The model follows the specified rotation, not a result-derived value.
        expected.rotate_left(1);
    }
    check(&native, &expected)?;
    for case in &CASES {
        let value = case.expected.map(|i| expected[i]);
        for _ in 0..warmup {
            operation(&native, case, value)?;
        }
        let counts = count(operations, || operation(&native, case, value))?;
        check(&native, &expected)?;
        // Formatting, final checks and fixture lifetime are outside the window.
        print!(
            "{{\"probe\":\"native-list-read-alloc-v1\",\"storage\":\"ByteStore-memory\",\"layout\":\"{}\",\"rotations\":{},\"wrap_verified\":false,\"list_elements\":4,\"value_bytes\":{},\"operation\":\"{}\",\"index\":{},\"expected_present\":{},\"operations\":{},\"warmup_operations\":{},\"debug_assertions\":{},\"response_verified\":true,\"final_state_verified\":true",
            if rotated {
                "rotated_lpop_rpush"
            } else {
                "fresh_rpush"
            },
            usize::from(rotated),
            width,
            case.name,
            case.index,
            value.is_some(),
            operations,
            warmup,
            cfg!(debug_assertions),
        );
        for (name, value) in NAMES.iter().zip(counts) {
            print!(",\"{name}\":{value}");
        }
        println!(
            ",\"allocation_calls_including_realloc\":{},\"requested_bytes_including_realloc\":{}}}",
            counts[Metric::AllocCalls as usize]
                + counts[Metric::ZeroedCalls as usize]
                + counts[Metric::ReallocCalls as usize],
            counts[Metric::AllocBytes as usize]
                + counts[Metric::ZeroedBytes as usize]
                + counts[Metric::ReallocBytes as usize],
        );
    }
    Ok(())
}
fn positive(value: Option<String>, default: usize) -> io::Result<usize> {
    let n = value.map_or(Ok(default), |value| {
        value
            .parse()
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "positive integer required"))
    })?;
    if n == 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "positive integer required",
        ));
    }
    Ok(n)
}
fn main() -> io::Result<()> {
    let mut args = std::env::args().skip(1);
    let operations = positive(args.next(), 256)?;
    let warmup = positive(args.next(), 16)?;
    if args.next().is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: list-read-alloc [OPERATIONS [WARMUP]]",
        ));
    }
    for width in [0, 32, 4096, 512 * 1024] {
        for rotated in [false, true] {
            fixture(width, rotated, operations, warmup)?;
        }
    }
    Ok(())
}
