//! Whole Store lifetime controls. Normal and allocator-census builds are separate.
#[allow(dead_code)]
#[path = "../../f7_store.rs"]
mod f7;
mod metrics;
#[allow(dead_code)]
#[path = "../../../../src/store.rs"]
mod q8;

use metrics::Reporter;
use serde_json::{Value, json};
use std::hash::BuildHasherDefault;
use std::hint::black_box;
use std::sync::Arc;
use std::time::{Duration, Instant};

// This is a trusted-key comparison. Both products can use the same public fast
// hasher family; the production RandomState default is not changed by the patch.
type Hash = BuildHasherDefault<kevy_hash::FxHasher>;
type Keys = Arc<Vec<[u8; 64]>>;
const ABSENT: u64 = u64::MAX;

fn pattern(id: usize, version: u64) -> u8 {
    ((id as u64)
        .wrapping_mul(151)
        .wrapping_add(version.wrapping_mul(17))
        % 251
        + 1) as u8
}
fn fill(bytes: &mut [u8], id: usize, version: u64) {
    bytes.fill(pattern(id, version));
    bytes[..8].copy_from_slice(&(id as u64).to_le_bytes());
    bytes[8..16].copy_from_slice(&version.to_le_bytes());
}
fn valid(bytes: &[u8], id: usize, version: u64) -> bool {
    bytes[..8] == (id as u64).to_le_bytes()
        && bytes[8..16] == version.to_le_bytes()
        && bytes[16..].iter().all(|b| *b == pattern(id, version))
}
fn checksum(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes[..8].try_into().unwrap())
        ^ u64::from_le_bytes(bytes[8..16].try_into().unwrap()).rotate_left(17)
        ^ u64::from_le_bytes(bytes[bytes.len() - 8..].try_into().unwrap())
}
trait Payload {
    fn new(id: usize, version: u64) -> Self;
    fn valid(&self, id: usize, version: u64) -> bool;
    fn checksum(&self) -> u64;
}
struct Scalar(u64);
impl Payload for Scalar {
    fn new(id: usize, version: u64) -> Self {
        Self((id as u64).rotate_left(19) ^ version)
    }
    fn valid(&self, id: usize, version: u64) -> bool {
        self.0 == Self::new(id, version).0
    }
    fn checksum(&self) -> u64 {
        self.0
    }
}
struct Inline([u8; 4096]);
impl Payload for Inline {
    fn new(id: usize, version: u64) -> Self {
        let mut x = Self([0; 4096]);
        fill(&mut x.0, id, version);
        x
    }
    fn valid(&self, id: usize, version: u64) -> bool {
        valid(&self.0, id, version)
    }
    fn checksum(&self) -> u64 {
        checksum(&self.0)
    }
}
struct Boxed(Box<Inline>);
impl Payload for Boxed {
    fn new(id: usize, version: u64) -> Self {
        Self(Box::new(Inline::new(id, version)))
    }
    fn valid(&self, id: usize, version: u64) -> bool {
        self.0.valid(id, version)
    }
    fn checksum(&self) -> u64 {
        self.0.checksum()
    }
}
struct Owned(Vec<u8>);
impl Payload for Owned {
    fn new(id: usize, version: u64) -> Self {
        let mut x = Self(vec![0; 64]);
        fill(&mut x.0, id, version);
        x
    }
    fn valid(&self, id: usize, version: u64) -> bool {
        valid(&self.0, id, version)
    }
    fn checksum(&self) -> u64 {
        checksum(&self.0)
    }
}
trait Backend {
    fn set(&self, id: usize, version: u64, expires: Option<Instant>);
    fn read(&self, id: usize) -> Option<u64>;
    fn verify(&self, id: usize, expected: u64) -> bool;
    fn remove(&self, id: usize) -> bool;
    fn sweep(&self, budget: usize) -> usize;
    fn compact(&self);
    fn geometry(&self) -> Value;
}
macro_rules! native {
    ($name:ident,$module:ident,$compact:expr) => {
        struct $name<V>($module::Store<u64,V,Hash>);
        impl<V:Payload> Backend for $name<V> {
            fn set(&self,id:usize,version:u64,expires:Option<Instant>) {
                let v=V::new(id,version);
                if let Some(t)=expires { drop(self.0.insert_until(id as u64,v,t)); }
                else { drop(self.0.insert(id as u64,v)); }
            }
            fn read(&self,id:usize)->Option<u64> { self.0.read(&(id as u64),|v|v.map(Payload::checksum)) }
            fn verify(&self,id:usize,expected:u64)->bool {
                self.0.read(&(id as u64),|v|if expected==ABSENT {v.is_none()} else {v.is_some_and(|v|v.valid(id,expected))})
            }
            fn remove(&self,id:usize)->bool { self.0.remove(&(id as u64)).is_some() }
            fn sweep(&self,budget:usize)->usize { self.0.sweep(budget).removed }
            fn compact(&self) { ($compact)(&self.0); }
            fn geometry(&self)->Value {
                let (mut resident,mut cap,mut bytes)=(0,0,0);
                for s in &self.0.shards { let g=s.0.read(); resident+=g.entries.len();cap+=g.entries.capacity();bytes+=g.entries.allocation_size(); }
                json!({"resident":resident,"insert_capacity_lower_bound":cap,"table_allocation_bytes":bytes,
                    "record_size":std::mem::size_of::<$module::Record<u64,V>>(),"record_align":std::mem::align_of::<$module::Record<u64,V>>(),
                    "key_value_tuple_size":std::mem::size_of::<(u64,V)>(),"needs_drop":std::mem::needs_drop::<(u64,V)>()})
            }
        }
    }
}
native!(OldNative, f7, |_: &f7::Store<u64, V, Hash>| panic!(
    "F7 has no compaction API"
));
native!(NewNative, q8, |s: &q8::Store<u64, V, Hash>| s
    .shrink_to_fit());

macro_rules! bytes_backend {
    ($name:ident,$module:ident,$compact:expr) => {
        struct $name<const L:usize> { store:$module::Store<Box<[u8]>,Box<[u8]>,Hash>,keys:Keys }
        impl<const L:usize> Backend for $name<L> {
            fn set(&self,id:usize,version:u64,expires:Option<Instant>) {
                assert!(expires.is_none());
                let mut input=[0;L]; fill(&mut input,id,version);
                drop(self.store.insert(Box::<[u8]>::from(self.keys[id].as_slice()),Box::<[u8]>::from(input.as_slice())));
            }
            fn read(&self,id:usize)->Option<u64> { self.store.read(self.keys[id].as_slice(),|v|v.map(|v|checksum(v))) }
            fn verify(&self,id:usize,expected:u64)->bool {
                self.store.read(self.keys[id].as_slice(),|v|if expected==ABSENT {v.is_none()} else {v.is_some_and(|v|v.len()==L&&valid(v,id,expected))})
            }
            fn remove(&self,id:usize)->bool { self.store.remove(self.keys[id].as_slice()).is_some() }
            fn sweep(&self,_:usize)->usize {panic!("not part of the byte capacity contract")}
            fn compact(&self) { ($compact)(&self.store); }
            fn geometry(&self)->Value {
                let (mut resident,mut cap,mut bytes)=(0,0,0);
                for s in &self.store.shards {let g=s.0.read();resident+=g.entries.len();cap+=g.entries.capacity();bytes+=g.entries.allocation_size();}
                json!({"resident":resident,"insert_capacity_lower_bound":cap,"table_allocation_bytes":bytes,
                    "record_size":std::mem::size_of::<$module::Record<Box<[u8]>,Box<[u8]>>>(),
                    "record_align":std::mem::align_of::<$module::Record<Box<[u8]>,Box<[u8]>>>(),"needs_drop":true})
            }
        }
    }
}
bytes_backend!(
    OldBytes,
    f7,
    |_: &f7::Store<Box<[u8]>, Box<[u8]>, Hash>| panic!("F7 has no compaction API")
);
bytes_backend!(NewBytes, q8, |s: &q8::Store<Box<[u8]>, Box<[u8]>, Hash>| s
    .shrink_to_fit());
struct Kevy<const L: usize> {
    store: kevy_embedded::Store,
    keys: Keys,
}
impl<const L: usize> Backend for Kevy<L> {
    fn set(&self, id: usize, version: u64, expires: Option<Instant>) {
        assert!(expires.is_none());
        let mut input = [0; L];
        fill(&mut input, id, version);
        self.store.set(&self.keys[id], &input).unwrap();
    }
    fn read(&self, id: usize) -> Option<u64> {
        self.store
            .get_with(&self.keys[id], |v| v.map(checksum))
            .unwrap()
    }
    fn verify(&self, id: usize, expected: u64) -> bool {
        self.store
            .get_with(&self.keys[id], |v| {
                if expected == ABSENT {
                    v.is_none()
                } else {
                    v.is_some_and(|v| v.len() == L && valid(v, id, expected))
                }
            })
            .unwrap()
    }
    fn remove(&self, id: usize) -> bool {
        self.store.del(&[self.keys[id].as_slice()]).unwrap() == 1
    }
    fn sweep(&self, _: usize) -> usize {
        panic!("not part of the byte capacity contract")
    }
    fn compact(&self) {
        panic!("Kevy has no equivalent public shrink API")
    }
    fn geometry(&self) -> Value {
        let (mut resident, mut charged) = (0usize, 0u64);
        self.store.for_each_shard(|s| {
            resident += s.dbsize();
            charged += s.used_memory();
        });
        json!({"resident":resident,"charged_used_memory_bytes":charged,"table_allocation_bytes":null,
            "insert_capacity_lower_bound":null,"mapped_reservation_bytes":kevy_madvise::mapped_bytes()})
    }
}

struct Input {
    scenario: String,
    engine: String,
    layout: String,
    policy: String,
    n: usize,
    shards: usize,
    ops: usize,
    mode: String,
    seed: usize,
    denom: usize,
}
fn permute(i: usize, n: usize, seed: usize) -> usize {
    i.wrapping_mul(0x9e3779b97f4a7c15usize).wrapping_add(seed) & (n - 1)
}
fn mixed_key(i: usize, n: usize, seed: usize) -> usize {
    permute(i, n, seed.wrapping_add(i / n))
}
fn verify<B: Backend>(store: &B, model: &[u64]) {
    for (id, &version) in model.iter().enumerate() {
        assert!(
            store.verify(id, version),
            "state mismatch at key {id}, expected {version}"
        );
    }
    assert_eq!(
        store.geometry()["resident"].as_u64().unwrap() as usize,
        model.iter().filter(|v| **v != ABSENT).count()
    );
}
fn emit<B: Backend>(r: &mut Reporter, p: metrics::Phase, b: &B) {
    r.emit(p, b.geometry(), true);
}
fn capacity<B: Backend>(a: &Input, b: &B, r: &mut Reporter, model: &mut [u64]) {
    let n = a.n;
    let keep = n / 16;
    let p = r.measure("grow", n, n, "insert", |i| {
        b.set(i, 0, None);
        i as u64
    });
    emit(r, p, b);
    model[..n].fill(0);
    verify(b, model);
    let p = r.measure("peak_read", a.ops, a.ops, "read", |i| {
        b.read(permute(i, n, a.seed)).unwrap()
    });
    emit(r, p, b);
    let p = r.measure("peak_mixed50", a.ops, a.ops, "read_or_replace", |i| {
        let k = mixed_key(i, n, a.seed);
        if i % 2 == 0 {
            b.set(k, 1 + (i / n) as u64, None);
            1
        } else {
            b.read(k).unwrap()
        }
    });
    emit(r, p, b);
    for i in (0..a.ops).step_by(2) {
        model[mixed_key(i, n, a.seed)] = 1 + (i / n) as u64;
    }
    verify(b, model);
    let p = r.measure("peak_churn", n, 2 * n, "remove_insert_pair", |i| {
        let k = permute(i, n, a.seed);
        assert!(b.remove(k));
        b.set(n + k, 2, None);
        1
    });
    emit(r, p, b);
    model[..n].fill(ABSENT);
    model[n..2 * n].fill(2);
    verify(b, model);
    let p = r.measure("delete_to_trough", n - keep, n - keep, "remove", |i| {
        assert!(b.remove(n + keep + i));
        1
    });
    emit(r, p, b);
    model[n + keep..2 * n].fill(ABSENT);
    verify(b, model);
    let p = r.measure(
        "maintenance",
        1,
        usize::from(a.policy == "shrink"),
        "whole_store_maintenance",
        |_| {
            if a.policy == "shrink" {
                b.compact();
            }
            0
        },
    );
    emit(r, p, b);
    verify(b, model);
    let p = r.measure("trough_read", a.ops, a.ops, "read", |i| {
        b.read(n + permute(i, keep, a.seed)).unwrap()
    });
    emit(r, p, b);
    let p = r.measure("trough_mixed50", a.ops, a.ops, "read_or_replace", |i| {
        let k = n + mixed_key(i, keep, a.seed);
        if i % 2 == 0 {
            b.set(k, 3 + (i / keep) as u64, None);
            1
        } else {
            b.read(k).unwrap()
        }
    });
    emit(r, p, b);
    for i in (0..a.ops).step_by(2) {
        model[n + mixed_key(i, keep, a.seed)] = 3 + (i / keep) as u64;
    }
    verify(b, model);
    let p = r.measure("regrow", n - keep, n - keep, "insert", |i| {
        b.set(2 * n + i, 4, None);
        1
    });
    emit(r, p, b);
    model[2 * n..3 * n - keep].fill(4);
    verify(b, model);
    let key = |i, shift| {
        let j = permute(i, n, a.seed.wrapping_add(shift));
        if j < keep { n + j } else { 2 * n + j - keep }
    };
    let p = r.measure("regrown_read", a.ops, a.ops, "read", |i| {
        b.read(key(i, 0)).unwrap()
    });
    emit(r, p, b);
    let p = r.measure("regrown_mixed50", a.ops, a.ops, "read_or_replace", |i| {
        let k = key(i, i / n);
        if i % 2 == 0 {
            b.set(k, 5 + (i / n) as u64, None);
            1
        } else {
            b.read(k).unwrap()
        }
    });
    emit(r, p, b);
    for i in (0..a.ops).step_by(2) {
        model[key(i, i / n)] = 5 + (i / n) as u64;
    }
    verify(b, model);
    let p = r.measure("final_delete", n, n, "remove", |i| {
        assert!(b.remove(key(i, 0)));
        1
    });
    emit(r, p, b);
    model.fill(ABSENT);
    verify(b, model);
}
fn sweep<B: Backend>(a: &Input, b: &B, r: &mut Reporter, model: &mut [u64]) {
    let n = a.n;
    let past = Instant::now() - Duration::from_secs(1);
    let future = Instant::now() + Duration::from_secs(3600);
    let p = r.measure("expiry_fill", n, n, "insert_until", |i| {
        b.set(i, 0, Some(if i % a.denom == 0 { past } else { future }));
        1
    });
    emit(r, p, b);
    for (i, v) in model.iter_mut().take(n).enumerate() {
        *v = if i % a.denom == 0 { ABSENT } else { 0 };
    }
    // Exact logical reads before reclamation; expired residents are still physical.
    for (i, &v) in model.iter().enumerate() {
        assert!(b.verify(i, v));
    }
    let mut removed = 0;
    let p = r.measure("sweep", a.shards, a.shards, "one_shard_sweep", |_| {
        let k = b.sweep(1);
        removed += k;
        k as u64
    });
    emit(r, p, b);
    assert_eq!(removed, n.div_ceil(a.denom));
    verify(b, model);
    let count = n.div_ceil(a.denom);
    let p = r.measure("refill", count, count, "insert", |i| {
        b.set(i * a.denom, 1, None);
        1
    });
    emit(r, p, b);
    for i in (0..n).step_by(a.denom) {
        model[i] = 1;
    }
    verify(b, model);
    let p = r.measure("post_expiry_read", a.ops, a.ops, "read", |i| {
        b.read(permute(i, n, a.seed)).unwrap()
    });
    emit(r, p, b);
    let p = r.measure(
        "no_due_sweep",
        a.shards,
        a.shards,
        "one_shard_sweep",
        |_| {
            assert_eq!(b.sweep(1), 0);
            0
        },
    );
    emit(r, p, b);
    let p = r.measure("final_delete", n, n, "remove", |i| {
        assert!(b.remove(i));
        1
    });
    emit(r, p, b);
    model.fill(ABSENT);
    verify(b, model);
}
fn run<B: Backend>(a: &Input, factory: impl FnOnce() -> B) {
    let mut model = vec![ABSENT; 3 * a.n];
    // Prime stdout and all fixture allocations before the tracked baseline.
    println!(
        "{}",
        json!({"kind":"start","scenario":a.scenario,"engine":a.engine,"layout":a.layout,"policy":a.policy,
        "n":a.n,"shards":a.shards,"ops":a.ops,"seed":a.seed,"expiry_denom":a.denom,"mode":a.mode,
        "census_build":cfg!(feature="census"),"hash":"trusted-key kevy-hash FxHasher; production default unchanged",
        "initial_memory":metrics::memory()})
    );
    let mut reporter = Reporter::new(a.mode == "latency");
    let clock = reporter.measure(
        "clock_control",
        if a.mode == "latency" { a.ops } else { 1 },
        0,
        "empty_action",
        |i| black_box(i as u64),
    );
    reporter.emit(clock, Value::Null, false);
    let mut factory = Some(factory);
    let mut store = None;
    let p = reporter.measure("construct", 1, 0, "store_constructor", |_| {
        store = Some(factory.take().unwrap()());
        0
    });
    let store = store.unwrap();
    emit(&mut reporter, p, &store);
    if a.scenario == "capacity" {
        capacity(a, &store, &mut reporter, &mut model);
    } else {
        sweep(a, &store, &mut reporter, &mut model);
    }
    reporter.finish();
    // All keys have already been synchronously deleted. Kevy may still free its
    // empty tables on a detached thread; close is diagnostic, never total-ranked.
    let mut store = Some(store);
    let p = reporter.measure("handle_close_diagnostic", 1, 0, "handle_drop", |_| {
        drop(store.take());
        0
    });
    reporter.emit(p, Value::Null, false);
}
fn run_native<V: Payload>(a: &Input) {
    match a.engine.as_str() {
        "f7" => run(a, || {
            OldNative::<V>(f7::Store::with_hasher_and_shards(
                0,
                a.shards,
                Hash::default(),
            ))
        }),
        "q8" => run(a, || {
            NewNative::<V>(q8::Store::with_hasher_and_shards(
                0,
                a.shards,
                Hash::default(),
            ))
        }),
        _ => panic!("native values require a native engine"),
    }
}
fn run_bytes<const L: usize>(a: &Input) {
    assert_eq!(a.scenario, "capacity");
    let keys: Keys = Arc::new(
        (0..3 * a.n)
            .map(|i| {
                let mut k = [0; 64];
                fill(&mut k, i, 0x123456789abcdef0);
                k
            })
            .collect(),
    );
    match a.engine.as_str() {
        "f7" => run(a, || OldBytes::<L> {
            store: f7::Store::with_hasher_and_shards(0, a.shards, Hash::default()),
            keys: keys.clone(),
        }),
        "q8" => run(a, || NewBytes::<L> {
            store: q8::Store::with_hasher_and_shards(0, a.shards, Hash::default()),
            keys: keys.clone(),
        }),
        "kevy" => run(a, || Kevy::<L> {
            store: kevy_embedded::Store::open(
                kevy_embedded::Config::default()
                    .with_shards(a.shards)
                    .with_ttl_reaper_manual(),
            )
            .unwrap(),
            keys: keys.clone(),
        }),
        _ => panic!("unknown byte engine"),
    }
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    assert_eq!(
        args.len(),
        11,
        "scenario engine layout policy n shards ops mode seed expiry_denom"
    );
    let a = Input {
        scenario: args[1].clone(),
        engine: args[2].clone(),
        layout: args[3].clone(),
        policy: args[4].clone(),
        n: args[5].parse().unwrap(),
        shards: args[6].parse().unwrap(),
        ops: args[7].parse().unwrap(),
        mode: args[8].clone(),
        seed: args[9].parse().unwrap(),
        denom: args[10].parse().unwrap(),
    };
    assert!(matches!(a.scenario.as_str(), "capacity" | "sweep"));
    assert!(matches!(a.policy.as_str(), "retain" | "shrink"));
    assert!(a.policy != "shrink" || a.engine == "q8");
    assert!(
        a.n >= 16
            && a.n.is_power_of_two()
            && a.ops >= a.n
            && a.shards.is_power_of_two()
            && a.denom > 0
    );
    assert!(matches!(
        a.mode.as_str(),
        "throughput" | "latency" | "census"
    ));
    assert_eq!(a.mode == "census", cfg!(feature = "census"));
    match a.layout.as_str() {
        "scalar" => run_native::<Scalar>(&a),
        "inline4096" => run_native::<Inline>(&a),
        "box4096" => run_native::<Boxed>(&a),
        "owned64" => run_native::<Owned>(&a),
        "bytes64" => run_bytes::<64>(&a),
        "bytes4096" => run_bytes::<4096>(&a),
        _ => panic!("unknown layout"),
    }
}
