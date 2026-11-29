//! Same-build controls. Per-operation clocks are used only in the separate tail pass.
#[allow(dead_code)]
#[path = "../../../../../benchmarks/src/resources.rs"]
mod resources;

use serde_json::{Value, json};
use std::collections::hash_map::DefaultHasher;
use std::hash::BuildHasherDefault;
use std::hint::black_box;
use std::mem::size_of_val;
use std::time::{Duration, Instant};

type Hash = BuildHasherDefault<DefaultHasher>;
type Boxed = integrated_state::Store<u64, u64, Hash, false, false, false, false, 4>;
type Arena = integrated_arena::Store<u64, u64, Hash, 4>;
type Direct = integrated_direct::Store<u64, u64, Hash, 4>;
type Grouped<const T: usize> = integrated_grouped_swiss::Store<u64, u64, Hash, T>;
type Base = nazo_state::Store<u64, u64, Hash>;

// Baseline lacks TTL-only renewal: scalar-copy update is the matched logical
// state control. This is explicitly not a non-Clone renewal comparison.
trait ScalarRenew {
    fn renew(&self, key: u64, deadline: Option<Instant>) -> bool;
}
impl ScalarRenew for Base {
    fn renew(&self, key: u64, deadline: Option<Instant>) -> bool {
        self.update(key, |entry| match entry {
            Some(e) => (
                nazo_state::Change::Put {
                    value: *e.value,
                    expires_at: deadline,
                },
                true,
            ),
            None => (nazo_state::Change::Keep, false),
        })
    }
}

struct Input {
    kind: String,
    work: String,
    n: usize,
    ops: usize,
    latency: bool,
    shards: usize,
    ticks: f64,
}

fn cpu_ns() -> Option<u64> {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Valid initialized output pointer; this is an OS observation in the harness.
    (unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut t) } == 0)
        .then(|| t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64)
}

fn quantiles(mut v: Vec<u64>) -> Value {
    if v.is_empty() {
        return Value::Null;
    }
    v.sort_unstable();
    let n = v.len();
    let q = |a: usize, b: usize| v[(n * a).div_ceil(b) - 1];
    json!({"samples":n,"p50_ns":q(1,2),"p95_ns":q(95,100),"p99_ns":q(99,100),
        "p999_ns":(n>=100_000).then(||q(999,1000)),"max_ns":v[n-1],
        "method":"nearest rank; no timer subtraction; closed-loop operation latency"})
}

fn next(r: &mut u64) -> u64 {
    *r ^= *r << 13;
    *r ^= *r >> 7;
    *r ^= *r << 17;
    *r
}

fn measure(
    input: &Input,
    warmup: usize,
    sequential: bool,
    ops: usize,
    mut action: impl FnMut(u64) -> u64,
) -> Value {
    let mut rng = 0x4d595df4d0f33173u64;
    let mut warm_keys = vec![false; input.n];
    for _ in 0..warmup {
        let r = next(&mut rng);
        warm_keys[(r % input.n as u64) as usize] = true;
        black_box(action(r));
    }
    let mut samples = Vec::with_capacity(if input.latency { ops } else { 0 });
    let before = resources::usage(std::process::id(), input.ticks);
    let cpu_before = cpu_ns();
    let mut checksum = 0u64;
    let start = Instant::now();
    for i in 0..ops {
        let r = if sequential { i as u64 } else { next(&mut rng) };
        let stamp = input.latency.then(Instant::now);
        checksum = checksum.wrapping_add(black_box(action(r)));
        if let Some(stamp) = stamp {
            samples.push(stamp.elapsed().as_nanos() as u64);
        }
    }
    let elapsed = start.elapsed().as_nanos() as u64;
    let cpu = cpu_before.zip(cpu_ns()).map(|(a, b)| b - a);
    let after = resources::usage(std::process::id(), input.ticks);
    json!({"operations":ops,"elapsed_ns":elapsed,"ns_per_operation":elapsed as f64/ops as f64,
        "operations_per_second":ops as f64*1e9/elapsed as f64,"process_cpu_ns":cpu,
        "cpu_ns_per_operation":cpu.map(|x|x as f64/ops as f64),"checksum":checksum,
        "warmup_operations":warmup,"random_warmup_distinct_keys":warm_keys.iter().filter(|x|**x).count(),
        "sequential_measured_trace":sequential,"before":before,"after":after,"latency":quantiles(samples)})
}

// Calls remain visible for ELF inspection; the body uses exactly each public API.
#[inline(never)]
fn boxed_old(s: &Boxed, k: &u64) -> u64 {
    s.read(k, |v| v.copied().unwrap_or(0))
}
#[inline(never)]
fn boxed_direct(s: &Boxed, k: &u64) -> u64 {
    s.read_direct(k, |v| v.copied().unwrap_or(0))
}
#[inline(never)]
fn arena_old(s: &Arena, k: &u64) -> u64 {
    s.read(k, |v| v.copied().unwrap_or(0))
}
#[inline(never)]
fn arena_direct(s: &Arena, k: &u64) -> u64 {
    s.read_direct(k, |v| v.copied().unwrap_or(0))
}
#[inline(never)]
fn baseline_read(s: &Base, k: &u64) -> u64 {
    s.read(k, |v| v.copied().unwrap_or(0))
}

#[inline(never)]
fn direct_read(s: &Direct, k: &u64) -> u64 {
    s.read_direct(k, |v| v.copied().unwrap_or(0))
}
#[inline(never)]
fn grouped_read<const T: usize>(s: &Grouped<T>, k: &u64) -> u64 {
    s.read_direct(k, |v| v.copied().unwrap_or(0))
}

macro_rules! bench {
    ($input:ident, $store_type:ty, $reader:ident, $prepare:ident, $change:path) => {{
        let input = &$input;
        let s = <$store_type>::with_hasher_and_shards(input.n, input.shards, Hash::default());
        let future = Instant::now() + Duration::from_secs(3600);
        for k in 0..input.n as u64 {
            if input.work == "ttl-read" || input.work == "renew" {
                s.insert_until(k, k + 1, future + Duration::from_nanos(k % 17));
            } else { s.insert(k, k + 1); }
        }
        let keys: Vec<_> = (0..input.n as u64).collect();
        let mut meta = json!({});
        let result = match input.work.as_str() {
            "read" | "ttl-read" => measure(input, 10_000, false, input.ops, |r| $reader(&s, &(r % input.n as u64))),
            "miss" => measure(input, 10_000, false, input.ops, |r| $reader(&s, &(r % input.n as u64 + input.n as u64))),
            "build" | "resolve" | "hot" | "partial" => {
                let width = { let sample = s.$prepare(&keys[0]); size_of_val(&sample) };
                let before = resources::usage(std::process::id(), input.ticks);
                let c0 = cpu_ns();
                let t0 = Instant::now();
                let handles: Vec<_> = keys.iter().map(|k| s.$prepare(black_box(k))).collect();
                black_box(&handles);
                let build_ns = t0.elapsed().as_nanos() as u64;
                let build_cpu = c0.zip(cpu_ns()).map(|(a,b)|b-a);
                let after = resources::usage(std::process::id(), input.ticks);
                meta = json!({"hint_width_bytes":width,"hint_count":handles.len(),
                    "hint_vector_capacity":handles.capacity(),"hint_vector_requested_bytes":handles.capacity()*width,
                    "construction_ns":build_ns,"construction_cpu_ns":build_cpu,
                    "all_keys_preresolved":input.work=="hot"});
                if input.work == "hot" {
                    for h in &handles { black_box(h.read(|v|v.copied().unwrap())); }
                }
                if input.work == "build" {
                    let checksum: u64 = handles.iter().map(|h|h.read(|v|v.copied().unwrap())).sum();
                    json!({"operations":input.n,"elapsed_ns":build_ns,"ns_per_operation":build_ns as f64/input.n as f64,
                        "operations_per_second":input.n as f64*1e9/build_ns as f64,"process_cpu_ns":build_cpu,
                        "cpu_ns_per_operation":build_cpu.map(|x|x as f64/input.n as f64),
                        "checksum":checksum,"before":before,"after":after,"latency":null,
                        "checksum_scope":"post-timing validation of every constructed hint"})
                } else {
                    let sequential = input.work=="resolve";
                    measure(input, if sequential {0} else {10_000}, sequential,
                        if sequential {input.n} else {input.ops},
                        |r| handles[(r % input.n as u64) as usize].read(|v|v.copied().unwrap()))
                }
            }
            "renew" => { let mut step = 100u64; measure(input,10_000,false,input.ops,|r|{
                step+=1; u64::from(s.renew(r % input.n as u64,Some(future+Duration::from_nanos(step)))) }) },
            "churn" => measure(input,10_000,false,input.ops,|r|{
                let k=r % input.n as u64; let old=s.remove(&k).unwrap();
                assert!(s.insert(k,old).is_none()); old
            }),
            "tx2" => measure(input,10_000,false,input.ops,|r|{
                let a=r % input.n as u64; let b=(a+1)%input.n as u64;
                s.transaction([a,b],|e|{
                    let x=*e[0].unwrap().value;let y=*e[1].unwrap().value;
                    ([<$change>::set(x.wrapping_add(1)),<$change>::set(y.wrapping_sub(1))],x.wrapping_add(y))
                }).unwrap()
            }),
            "sparse-expire" => measure(input,100,false,input.ops,|r|{
                let k=r % input.n as u64;
                assert!(s.renew(k,Some(Instant::now())));
                let n=s.sweep(input.shards).removed;
                assert_eq!(n,1);s.insert_until(k,k+1,future);n as u64
            }),
            _=>panic!("unknown workload"),
        };
        assert_eq!(s.resident_len(),input.n);
        let mut expected: Vec<u64> = keys.iter().map(|k|k+1).collect();
        if input.work == "tx2" {
            let mut rng=0x4d595df4d0f33173u64;
            for _ in 0..10_000+input.ops {
                let a=(next(&mut rng)%input.n as u64) as usize;let b=(a+1)%input.n;
                expected[a]=expected[a].wrapping_add(1);expected[b]=expected[b].wrapping_sub(1);
            }
        }
        let mut final_digest=0xcbf29ce484222325u64;
        for (key,wanted) in keys.iter().zip(&expected) {
            let got=s.read(key,|v|v.copied().expect("exact final key presence"));
            assert_eq!(got,*wanted,"exact final key/value");
            final_digest=(final_digest ^ got).wrapping_mul(0x100000001b3);
        }
        let final_sum = expected.iter().copied().fold(0u64,u64::wrapping_add);
        assert_eq!(final_sum,(input.n as u64)*(input.n as u64+1)/2);
        json!({"result":result,"hint":meta,"final_resident":s.resident_len(),"final_sum":final_sum,"final_digest":final_digest,"all_final_keys_verified":true})
    }};
}

fn main() {
    let a: Vec<_> = std::env::args().collect();
    assert_eq!(a.len(), 7, "kind workload keys ops latency shards");
    let input = Input {
        kind: a[1].clone(),
        work: a[2].clone(),
        n: a[3].parse().unwrap(),
        ops: a[4].parse().unwrap(),
        latency: a[5] == "1",
        shards: a[6].parse().unwrap(),
        ticks: resources::ticks_per_second().unwrap(),
    };
    assert!(input.n > 1 && input.ops > 0);
    let data = match input.kind.as_str() {
        "direct-native" => bench!(
            input,
            Direct,
            direct_read,
            prepare_read,
            integrated_direct::Change<u64>
        ),
        "grouped-16" => bench!(
            input,
            Grouped<16>,
            grouped_read,
            prepare_read,
            integrated_grouped_swiss::Change<u64>
        ),
        "grouped-64" => bench!(
            input,
            Grouped<64>,
            grouped_read,
            prepare_read,
            integrated_grouped_swiss::Change<u64>
        ),
        "grouped-256" => bench!(
            input,
            Grouped<256>,
            grouped_read,
            prepare_read,
            integrated_grouped_swiss::Change<u64>
        ),
        "baseline" => bench!(
            input,
            Base,
            baseline_read,
            prepare_read,
            nazo_state::Change<u64>
        ),
        "box-old" => bench!(
            input,
            Boxed,
            boxed_old,
            prepare_read,
            integrated_state::Change<u64>
        ),
        "box-direct" => bench!(
            input,
            Boxed,
            boxed_direct,
            prepare_read,
            integrated_state::Change<u64>
        ),
        "box-narrow" => bench!(
            input,
            Boxed,
            boxed_direct,
            prepare_narrow_read,
            integrated_state::Change<u64>
        ),
        "arena-old" => bench!(
            input,
            Arena,
            arena_old,
            prepare_read,
            integrated_arena::Change<u64>
        ),
        "arena-direct" => bench!(
            input,
            Arena,
            arena_direct,
            prepare_read,
            integrated_arena::Change<u64>
        ),
        "arena-narrow" => bench!(
            input,
            Arena,
            arena_direct,
            prepare_narrow_read,
            integrated_arena::Change<u64>
        ),
        _ => panic!("unknown kind"),
    };
    println!(
        "{}",
        json!({"schema_version":1,"kind":input.kind,"workload":input.work,"keys":input.n,
        "requested_operations":input.ops,"latency_pass":input.latency,"shards":input.shards,"data":data,
        "scope":"exploratory guest; observed process CPU clock and RSS/PSS endpoints; no PMU claim",
        "baseline_renew_note":"scalar-copy update; no native non-Clone renewal comparison"})
    );
}
