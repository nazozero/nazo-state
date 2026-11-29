//! Lifetime/capacity census. Counted-build timings are diagnostic only.
mod allocation;
#[allow(dead_code)]
#[path = "../../../../../benchmarks/src/resources.rs"]
mod resources;

use serde::Serialize;
#[cfg(not(feature = "counted"))]
use std::alloc::System;
use std::collections::hash_map::DefaultHasher;
use std::hash::BuildHasherDefault;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

#[cfg(feature = "counted")]
#[global_allocator]
static ALLOCATOR: allocation::Counted = allocation::Counted;
#[cfg(not(feature = "counted"))]
#[global_allocator]
static ALLOCATOR: System = System;

static BIRTHS: AtomicUsize = AtomicUsize::new(0);
static DEATHS: AtomicUsize = AtomicUsize::new(0);

trait Payload {
    fn make(id: u64) -> Self;
    fn verify(&self, id: u64);
}
impl Payload for u64 {
    fn make(id: u64) -> Self {
        id ^ 0x3bf9_037d_52a6_c18e
    }
    fn verify(&self, id: u64) {
        assert_eq!(*self, Self::make(id));
    }
}
fn byte(id: u64) -> u8 {
    (id ^ (id >> 8) ^ 0x9b) as u8
}
impl Payload for Vec<u8> {
    fn make(id: u64) -> Self {
        vec![byte(id); 64]
    }
    fn verify(&self, id: u64) {
        assert_eq!(self.len(), 64);
        assert!(self.iter().all(|v| *v == byte(id)));
    }
}
impl Payload for [u8; 4096] {
    fn make(id: u64) -> Self {
        [byte(id); 4096]
    }
    fn verify(&self, id: u64) {
        assert!(self.iter().all(|v| *v == byte(id)));
    }
}

// Deliberately non-Clone. It adds one u64 identity to each tested payload.
// Lifetime counters are present in both allocator builds and explicitly paid.
struct Native<P> {
    id: u64,
    payload: P,
}
impl<P: Payload> Native<P> {
    fn new(id: u64) -> Self {
        let payload = P::make(id);
        BIRTHS.fetch_add(1, Ordering::Relaxed);
        Self { id, payload }
    }
    fn verify(&self, id: u64) -> u64 {
        assert_eq!(self.id, id);
        self.payload.verify(id);
        self.id + 1
    }
}
impl<P> Drop for Native<P> {
    fn drop(&mut self) {
        DEATHS.fetch_add(1, Ordering::Relaxed);
    }
}

type Hash = BuildHasherDefault<DefaultHasher>;
type Base<P> = nazo_state::Store<u64, Native<P>, Hash>;
type Boxed<P> = integrated_state::Store<u64, Native<P>, Hash, false, false, false, false, 4>;
type Arena<P> = integrated_arena::Store<u64, Native<P>, Hash, 4>;
type Direct<P> = integrated_direct::Store<u64, Native<P>, Hash, 4>;
type Grouped<P> = integrated_grouped_swiss::Store<u64, Native<P>, Hash, 64>;

#[derive(Clone, Copy, Serialize)]
struct Capacity {
    resident_records: usize,
    physical_cells: usize,
    cell_capacity: usize,
    cell_stride_bytes: usize,
    cell_capacity_bytes: usize,
    auxiliary_capacity_bytes: usize,
}

trait Table<P: Payload>: Sized {
    fn new(shards: usize) -> Self;
    fn put(&self, key: u64, value: Native<P>) -> Option<Native<P>>;
    fn take(&self, key: &u64) -> Option<Native<P>>;
    fn check(&self, key: &u64) -> Option<u64>;
    fn len(&self) -> usize;
    fn capacity(&self) -> Option<Capacity> {
        None
    }
}
macro_rules! table {
    ($kind:ident, $read:ident) => {
        impl<P: Payload> Table<P> for $kind<P> {
            fn new(shards: usize) -> Self {
                Self::with_hasher_and_shards(0, shards, Hash::default())
            }
            fn put(&self, key: u64, value: Native<P>) -> Option<Native<P>> {
                self.insert(key, value)
            }
            fn take(&self, key: &u64) -> Option<Native<P>> {
                self.remove(key)
            }
            fn check(&self, key: &u64) -> Option<u64> {
                self.$read(key, |v| v.map(|v| v.verify(*key)))
            }
            fn len(&self) -> usize {
                self.resident_len()
            }
        }
    };
}
table!(Base, read);
table!(Boxed, read_direct);
table!(Arena, read_direct);
impl<P: Payload> Table<P> for Direct<P> {
    fn new(shards: usize) -> Self {
        Self::with_hasher_and_shards(0, shards, Hash::default())
    }
    fn put(&self, key: u64, value: Native<P>) -> Option<Native<P>> {
        self.insert(key, value)
    }
    fn take(&self, key: &u64) -> Option<Native<P>> {
        self.remove(key)
    }
    fn check(&self, key: &u64) -> Option<u64> {
        self.read_direct(key, |v| v.map(|v| v.verify(*key)))
    }
    fn len(&self) -> usize {
        self.resident_len()
    }
    fn capacity(&self) -> Option<Capacity> {
        let s = self.storage_stats();
        Some(Capacity {
            resident_records: s.resident_records,
            physical_cells: s.physical_cells,
            cell_capacity: s.cell_capacity,
            cell_stride_bytes: s.cell_stride_bytes,
            cell_capacity_bytes: s.cell_capacity_bytes,
            auxiliary_capacity_bytes: s.auxiliary_capacity_bytes,
        })
    }
}
impl<P: Payload> Table<P> for Grouped<P> {
    fn new(shards: usize) -> Self {
        Self::with_hasher_and_shards(0, shards, Hash::default())
    }
    fn put(&self, key: u64, value: Native<P>) -> Option<Native<P>> {
        self.insert(key, value)
    }
    fn take(&self, key: &u64) -> Option<Native<P>> {
        self.remove(key)
    }
    fn check(&self, key: &u64) -> Option<u64> {
        self.read_direct(key, |v| v.map(|v| v.verify(*key)))
    }
    fn len(&self) -> usize {
        self.resident_len()
    }
    fn capacity(&self) -> Option<Capacity> {
        let s = self.storage_stats();
        Some(Capacity {
            resident_records: s.resident_records,
            physical_cells: s.physical_cells,
            cell_capacity: s.cell_capacity,
            cell_stride_bytes: s.cell_stride_bytes,
            cell_capacity_bytes: s.cell_capacity_bytes,
            auxiliary_capacity_bytes: s.auxiliary_capacity_bytes,
        })
    }
}

#[derive(Clone, Copy, Default, Serialize)]
struct Lifetime {
    births: usize,
    drops: usize,
}
fn lifetime() -> Lifetime {
    Lifetime {
        births: BIRTHS.load(Ordering::Relaxed),
        drops: DEATHS.load(Ordering::Relaxed),
    }
}

#[derive(Serialize)]
struct Phase {
    name: &'static str,
    operations: usize,
    wall_ns: u64,
    cpu_ns: Option<u64>,
    allocator_before: Option<allocation::Snapshot>,
    allocator_after: Option<allocation::Snapshot>,
    lifetime_before: Lifetime,
    lifetime_after: Lifetime,
    process_before: resources::Usage,
    process_after: resources::Usage,
    resident_records: usize,
    capacity: Option<Capacity>,
    validation_keys: usize,
    validation_checksum: u64,
    removed_identity_checksum: u64,
}

fn cpu_ns() -> Option<u64> {
    let mut stamp = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // Valid initialized output location, no allocator work in this observation.
    (unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut stamp) } == 0)
        .then(|| stamp.tv_sec as u64 * 1_000_000_000 + stamp.tv_nsec as u64)
}

fn phase<R>(name: &'static str, ops: usize, ticks: f64, action: impl FnOnce() -> R) -> (R, Phase) {
    // Procfs reads allocate: complete them before counter/timer acquisition.
    let process_before = resources::usage(std::process::id(), ticks);
    allocation::reset_peaks();
    let allocator_before = allocation::snapshot();
    let lifetime_before = lifetime();
    let cpu_before = cpu_ns();
    let start = Instant::now();
    let result = action();
    let wall_ns = start.elapsed().as_nanos() as u64;
    let cpu = cpu_before.zip(cpu_ns()).map(|(a, b)| b - a);
    let lifetime_after = lifetime();
    let allocator_after = allocation::snapshot();
    let process_after = resources::usage(std::process::id(), ticks);
    (
        result,
        Phase {
            name,
            operations: ops,
            wall_ns,
            cpu_ns: cpu,
            allocator_before,
            allocator_after,
            lifetime_before,
            lifetime_after,
            process_before,
            process_after,
            resident_records: 0,
            capacity: None,
            validation_keys: 0,
            validation_checksum: 0,
            removed_identity_checksum: 0,
        },
    )
}

fn validate<P: Payload, T: Table<P>>(table: &T, n: usize, phase: &mut Phase) {
    assert_eq!(table.len(), n);
    let mut keys = 0;
    let mut checksum = 0;
    if n > 0 {
        // Full contents for a declared fixed sample, outside timing/counters.
        for key in [0, n / 4, n / 2, 3 * n / 4, n - 1] {
            assert_eq!(table.check(&(key as u64)), Some(key as u64 + 1));
            checksum += key as u64 + 1;
            keys += 1;
        }
    }
    assert!(table.check(&(n as u64 + 1)).is_none());
    phase.resident_records = n;
    phase.capacity = table.capacity();
    phase.validation_keys = keys + 1;
    phase.validation_checksum = checksum;
}

#[derive(Serialize)]
struct Output<'a> {
    schema_version: u8,
    kind: &'a str,
    shape: &'a str,
    initial_keys: usize,
    final_inserted_keys: usize,
    shards: usize,
    allocator_mode: &'static str,
    glibc_version: Option<&'static str>,
    payload_size_bytes: usize,
    native_wrapper_size_bytes: usize,
    phases: [Phase; 6],
    final_lifetime: Lifetime,
    observation_scope: &'static str,
    timing_scope: &'static str,
}

fn run<P: Payload, T: Table<P>>(kind: &str, shape: &str, n: usize, shards: usize, ticks: f64) {
    let (_, zero) = phase("no-store-baseline", 0, ticks, || ());
    let (store, mut construct) = phase("construct-empty", 1, ticks, || T::new(shards));
    validate::<P, T>(&store, 0, &mut construct);
    let (_, mut insert) = phase("insert-n", n, ticks, || {
        for id in 0..n as u64 {
            assert!(store.put(id, Native::new(id)).is_none());
        }
        black_box(&store);
    });
    validate::<P, T>(&store, n, &mut insert);
    let (_, mut grow) = phase("insert-another-n", n, ticks, || {
        for id in n as u64..2 * n as u64 {
            assert!(store.put(id, Native::new(id)).is_none());
        }
        black_box(&store);
    });
    validate::<P, T>(&store, 2 * n, &mut grow);
    let (checksum, mut delete) = phase("remove-all", 2 * n, ticks, || {
        let mut checksum = 0u64;
        for id in 0..2 * n as u64 {
            let value = store.take(&id).unwrap();
            assert_eq!(value.id, id);
            // Preserve the returned complete native object without scanning
            // 4096 payload bytes as part of an otherwise constant-time removal.
            black_box(&value);
            checksum = checksum.wrapping_add(value.id + 1);
            drop(value);
        }
        checksum
    });
    assert_eq!(checksum, (2 * n as u64) * (2 * n as u64 + 1) / 2);
    delete.removed_identity_checksum = checksum;
    validate::<P, T>(&store, 0, &mut delete);
    let (_, drop_phase) = phase("drop-empty-store", 1, ticks, || drop(store));
    let final_lifetime = lifetime();
    assert_eq!(final_lifetime.births, 2 * n);
    assert_eq!(final_lifetime.drops, 2 * n);
    assert_eq!(insert.lifetime_after.drops, 0);
    assert_eq!(grow.lifetime_after.drops, 0);
    assert_eq!(delete.lifetime_after.drops, 2 * n);
    let output = Output {
        schema_version: 1,
        kind,
        shape,
        initial_keys: n,
        final_inserted_keys: 2 * n,
        shards,
        allocator_mode: allocation::mode(),
        glibc_version: allocation::runtime_glibc(),
        payload_size_bytes: size_of::<P>(),
        native_wrapper_size_bytes: size_of::<Native<P>>(),
        phases: [zero, construct, insert, grow, delete, drop_phase],
        final_lifetime,
        observation_scope: "Counters observe actual Rust GlobalAlloc calls and live blocks; procfs endpoints and lifetime RSS high water are distinct. Internal realloc overlap/libc allocations are not tracked. Capacity stats are available only where the public API exposes them.",
        timing_scope: "Counted-build times are diagnostic, not speed claims. Plain-System timings still include identical native lifetime counters, identity checks and black_box barriers; procfs, full payload validation, capacity census and JSON serialization are outside the timed/counted intervals.",
    };
    println!("{}", serde_json::to_string(&output).unwrap());
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(args.len(), 5, "kind shape keys shards");
    let kind = args[1].as_str();
    let shape = args[2].as_str();
    let n: usize = args[3].parse().unwrap();
    let shards: usize = args[4].parse().unwrap();
    assert!(n > 0 && n <= 65536);
    assert!(
        shape != "inline4096" || n <= 4096,
        "inline census limited to 4096 initial keys"
    );
    allocation::validate_runtime();
    let ticks = resources::ticks_per_second().unwrap();
    // Warm the observation helper before the no-store allocator baseline.
    black_box(resources::usage(std::process::id(), ticks));
    macro_rules! select {
        ($p:ty) => {
            match kind {
                "baseline" => run::<$p, Base<$p>>(kind, shape, n, shards, ticks),
                "box" => run::<$p, Boxed<$p>>(kind, shape, n, shards, ticks),
                "arena" => run::<$p, Arena<$p>>(kind, shape, n, shards, ticks),
                "direct" => run::<$p, Direct<$p>>(kind, shape, n, shards, ticks),
                "grouped-swiss" => run::<$p, Grouped<$p>>(kind, shape, n, shards, ticks),
                _ => panic!("unknown engine"),
            }
        };
    }
    match shape {
        "scalar" => select!(u64),
        "owned64" => select!(Vec<u8>),
        "inline4096" => select!([u8; 4096]),
        _ => panic!("unknown shape"),
    }
}
