//! Actual dynamic clock-call counting. No execution time or throughput measured.
#[allow(dead_code)]
#[path = "../sources/baseline.rs"]
mod baseline;
#[allow(dead_code)]
#[path = "../sources/candidate.rs"]
mod candidate;

use serde_json::json;
use std::hint::black_box;
use std::time::{Duration, Instant};

const CALLS: u64 = 10_000;
type Begin = unsafe extern "C" fn();
type End = unsafe extern "C" fn() -> u64;
type Ready = unsafe extern "C" fn() -> libc::c_int;

struct Counter {
    begin: Begin,
    end: End,
}
impl Counter {
    fn load() -> Option<Self> {
        // Only this research harness uses FFI. Engine source stays unchanged.
        unsafe {
            let begin = libc::dlsym(libc::RTLD_DEFAULT, c"nazo_clock_begin".as_ptr());
            let end = libc::dlsym(libc::RTLD_DEFAULT, c"nazo_clock_end".as_ptr());
            let ready = libc::dlsym(libc::RTLD_DEFAULT, c"nazo_clock_ready".as_ptr());
            if begin.is_null() || end.is_null() || ready.is_null() {
                return None;
            }
            let ready: Ready = std::mem::transmute(ready);
            if ready() == 0 {
                return None;
            }
            Some(Self {
                begin: std::mem::transmute(begin),
                end: std::mem::transmute(end),
            })
        }
    }
    fn begin(&self) {
        unsafe { (self.begin)() }
    }
    fn end(&self) -> u64 {
        unsafe { (self.end)() }
    }
}

macro_rules! control {
    ($function:ident, $module:ident, $candidate:expr) => {
        fn $function(counter: &Counter) -> Vec<serde_json::Value> {
            let store = $module::Store::<u64, u64>::with_shards(0, 256);
            store.insert(1, 11);
            store.insert(2, 22);
            let deadline = Instant::now() + Duration::from_secs(3600);
            store.insert_until(3, 33, deadline);
            store.insert_until(4, 44, deadline);
            let mut results = Vec::new();
            for cell in ["empty", "missing", "untimed", "ttl_two_keys"] {
                let call = || -> u64 {
                    match cell {
                        "empty" => store.transaction([], |_| ([], 0)).unwrap(),
                        "missing" => store.transaction([101, 102], |entries| {
                            assert!(entries.iter().all(Option::is_none));
                            ([$module::Change::Keep, $module::Change::Keep], 0)
                        }).unwrap(),
                        "untimed" => store.transaction([1, 2], |entries| {
                            let values = entries.map(|entry| *entry.unwrap().value);
                            assert_eq!(values, [11, 22]);
                            ([$module::Change::Keep, $module::Change::Keep], values[0] + values[1])
                        }).unwrap(),
                        "ttl_two_keys" => store.transaction([3, 4], |entries| {
                            let values = entries.map(|entry| *entry.unwrap().value);
                            assert_eq!(values, [33, 44]);
                            ([$module::Change::Keep, $module::Change::Keep], values[0] + values[1])
                        }).unwrap(),
                        _ => unreachable!(),
                    }
                };
                for _ in 0..128 { black_box(call()); }
                let mut checksum = 0_u64;
                counter.begin();
                for _ in 0..CALLS { checksum += black_box(call()); }
                let actual = counter.end();
                let expected_checksum = match cell {
                    "untimed" => CALLS * 33,
                    "ttl_two_keys" => CALLS * 77,
                    _ => 0,
                };
                assert_eq!(checksum, expected_checksum);
                let expected_calls = if $candidate && cell != "ttl_two_keys" { 0 } else { CALLS };
                results.push(json!({"label": stringify!($module), "cell": cell,
                    "api_calls": CALLS, "monotonic_clock_calls": actual,
                    "expected_clock_calls": expected_calls,
                    "matches_expectation": actual == expected_calls,
                    "callback_results_verified": true, "checksum": checksum}));
            }
            results
        }
    }
}
control!(count_baseline, baseline, false);
control!(count_candidate, candidate, true);

fn main() {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../source-manifest.json")).unwrap();
    let Some(counter) = Counter::load() else {
        println!(
            "{}",
            json!({"status":"not_observed", "reason":"counter preload or next clock symbol unavailable", "manifest":manifest})
        );
        return;
    };
    counter.begin();
    black_box(Instant::now());
    let positive = counter.end();
    if positive != 1 {
        println!(
            "{}",
            json!({"status":"not_observed", "reason":"Instant::now positive control did not produce exactly one dynamic CLOCK_MONOTONIC call", "positive_control":positive,"manifest":manifest})
        );
        return;
    }
    let mut results = count_baseline(&counter);
    results.extend(count_candidate(&counter));
    let all_matched = results.iter().all(|row| row["matches_expectation"] == true);
    println!(
        "{}",
        json!({"status":"observed", "kind":"clock invocation counts only",
        "positive_control":positive, "fixed_api_calls_per_cell":CALLS,
        "counter":"thread-local LD_PRELOAD clock_gettime(CLOCK_MONOTONIC)",
        "warmup_calls_per_cell":128,"all_matched":all_matched,
        "performance_measured":false,"results":results,"manifest":manifest})
    );
}
