use nazo_state::{Change, Store};
use std::hint::black_box;
#[cfg(not(feature = "count-alloc"))]
use std::time::Instant;

#[cfg(feature = "count-alloc")]
mod alloc {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    pub static CALLS: AtomicU64 = AtomicU64::new(0);
    pub static BYTES: AtomicU64 = AtomicU64::new(0);
    struct Counting;
    #[global_allocator]
    static ALLOC: Counting = Counting;
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 {
            CALLS.fetch_add(1, Relaxed);
            BYTES.fetch_add(l.size() as u64, Relaxed);
            unsafe { System.alloc(l) }
        }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
            unsafe { System.dealloc(p, l) }
        }
    }
    pub fn snapshot() -> (u64, u64) {
        (CALLS.load(Relaxed), BYTES.load(Relaxed))
    }
}

#[cfg(not(feature = "count-alloc"))]
#[repr(C)]
struct Timespec {
    sec: i64,
    nsec: i64,
}
#[cfg(not(feature = "count-alloc"))]
unsafe extern "C" {
    fn clock_gettime(clk: i32, t: *mut Timespec) -> i32;
}
#[cfg(not(feature = "count-alloc"))]
fn cpu_ns() -> u64 {
    let mut t = Timespec { sec: 0, nsec: 0 };
    assert_eq!(unsafe { clock_gettime(3, &mut t) }, 0); // Linux CLOCK_THREAD_CPUTIME_ID
    (t.sec * 1_000_000_000 + t.nsec) as u64
}

#[derive(Copy, Clone)]
enum Method {
    Dynamic,
    Transaction,
    Normalized,
    Single,
}
impl Method {
    fn name(self) -> &'static str {
        match self {
            Self::Dynamic => "dynamic",
            Self::Transaction => "transaction",
            Self::Normalized => "normalize_transaction",
            Self::Single => "single",
        }
    }
}
const GROUPS: usize = 32;

// RandomState stays per store. All methods use this same store and the same requests.
fn fixture<const N: usize, const U: usize>(
    shards: usize,
) -> (Store<u64, u64>, Vec<[u64; N]>, Vec<[u64; U]>, [usize; U]) {
    let store = Store::with_shards(GROUPS * U, shards);
    let mut unique = Vec::new();
    let mut requests = Vec::new();
    for group in 0..GROUPS {
        let keys: [u64; U] = std::array::from_fn(|i| (group * U + i) as u64);
        for &key in &keys {
            if key % 5 != 3 {
                store.insert(key, key + 1);
            }
        }
        requests.push(std::array::from_fn(|i| keys[i % U]));
        unique.push(keys);
    }
    let mut weights = [0; U];
    for i in 0..N {
        weights[i % U] += 1;
    }
    (store, requests, unique, weights)
}

#[inline(never)]
fn read_dynamic(store: &Store<u64, u64>, request: &[&u64]) -> usize {
    store
        .read_many(black_box(request), |entries| {
            entries.iter().filter(|v| v.is_some()).count()
        })
        .unwrap()
}

#[inline(never)]
fn read_transaction<const U: usize>(
    store: &Store<u64, u64>,
    keys: &[u64; U],
    weights: &[usize; U],
) -> usize {
    store
        .transaction(*black_box(keys), |entries| {
            let n = entries
                .iter()
                .zip(weights)
                .filter_map(|(e, &w)| e.is_some().then_some(w))
                .sum();
            (std::array::from_fn(|_| Change::Keep), n)
        })
        .unwrap()
}

// A runtime caller with repeated inputs has to recover multiplicity before using
// the distinct-key transaction API. Only the observed unique arities dispatch.
#[inline(never)]
fn normalize_transaction(store: &Store<u64, u64>, request: &[u64]) -> usize {
    let mut keys = [0; 64];
    let mut weights = [0; 64];
    let mut len = 0;
    for &key in black_box(request) {
        let pos = keys[..len]
            .iter()
            .position(|&k| k == key)
            .unwrap_or_else(|| {
                keys[len] = key;
                len += 1;
                len - 1
            });
        weights[pos] += 1;
    }
    macro_rules! read {
        ($u:literal) => {
            read_transaction::<$u>(
                store,
                keys[..$u].try_into().unwrap(),
                weights[..$u].try_into().unwrap(),
            )
        };
    }
    match len {
        1 => read!(1),
        4 => read!(4),
        _ => unreachable!(),
    }
}

fn scenario<const N: usize, const U: usize>(shards: usize, round: usize) {
    let (store, requests, unique, weights) = fixture::<N, U>(shards);
    let refs: Vec<[&u64; N]> = requests.iter().map(|keys| keys.each_ref()).collect();
    let mut methods = vec![Method::Dynamic, Method::Transaction];
    if N == 1 {
        methods.push(Method::Single);
    }
    if U < N {
        methods.push(Method::Normalized);
    }
    let nmethods = methods.len();
    methods.rotate_left(round % nmethods);
    let nops = if N >= 32 { 20_000 } else { 85_000 };
    for method in methods {
        let op = |i: usize| {
            let g = i % GROUPS;
            match method {
                Method::Dynamic => read_dynamic(&store, &refs[g]),
                Method::Transaction => read_transaction(&store, &unique[g], &weights),
                Method::Normalized => normalize_transaction(&store, &requests[g]),
                Method::Single => {
                    store.read(black_box(&requests[g][0]), |e| usize::from(e.is_some()))
                }
            }
        };
        for (g, keys) in requests.iter().enumerate() {
            assert_eq!(op(g), keys.iter().filter(|&&k| k % 5 != 3).count());
        }
        let work = |iterations: usize| {
            let mut sum = 0usize;
            for i in 0..iterations {
                sum += op(black_box(i));
            }
            black_box(sum)
        };
        work(2_000);
        let name = method.name();
        #[cfg(feature = "count-alloc")]
        {
            let before = alloc::snapshot();
            work(2_048);
            let after = alloc::snapshot();
            println!(
                "{{\"n\":{N},\"u\":{U},\"shards\":{shards},\"method\":\"{name}\",\"iterations\":2048,\"alloc_calls\":{},\"alloc_bytes\":{}}}",
                after.0 - before.0,
                after.1 - before.1
            );
            let _ = nops;
        }
        #[cfg(not(feature = "count-alloc"))]
        {
            let start_cpu = cpu_ns();
            let start = Instant::now();
            let checksum = work(nops);
            let wall = start.elapsed().as_nanos();
            let cpu = cpu_ns() - start_cpu;
            let mut latency = Vec::with_capacity(8192);
            for i in 0..8192 {
                let t = Instant::now();
                black_box(op(black_box(i)));
                latency.push(t.elapsed().as_nanos() as u64);
            }
            latency.sort_unstable();
            let pct = |permille: usize| latency[(latency.len() * permille).div_ceil(1000) - 1];
            println!(
                "{{\"n\":{N},\"u\":{U},\"shards\":{shards},\"round\":{round},\"method\":\"{name}\",\"iterations\":{nops},\"checksum\":{checksum},\"wall_ns\":{wall},\"thread_cpu_ns\":{cpu},\"latency_samples\":8192,\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{}}}",
                pct(950),
                pct(990),
                pct(999)
            );
        }
    }
}

fn main() {
    let round: usize = std::env::args().nth(1).unwrap().parse().unwrap();
    for shards in [1, 256] {
        scenario::<1, 1>(shards, round);
        scenario::<2, 2>(shards, round);
        scenario::<8, 8>(shards, round);
        scenario::<63, 63>(shards, round);
        scenario::<8, 1>(shards, round);
        scenario::<63, 4>(shards, round);
    }
}
