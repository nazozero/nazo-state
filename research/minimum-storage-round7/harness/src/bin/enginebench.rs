//! Complete Baseline API paths; the only candidate delta is six hash predicates.
use minimum_storage_harness::{
    Bytes, Context, Fold, Key, Large, Owned, Payload, Seeded, Sip, expected_word, measure,
    permutation,
};
use std::hint::black_box;
use std::time::{Duration, Instant};

trait Engine<K: Key, V: Payload, S: Seeded>: Sized {
    fn new(capacity: usize, shards: usize, hasher: S) -> Self;
    fn read(&self, key: &K) -> Option<u64>;
    fn insert(&self, key: K, value: V) -> Option<V>;
    fn update(&self, key: K, value: V) -> u64;
    fn remove(&self, key: &K) -> Option<V>;
    fn tx2(&self, keys: [K; 2], values: [V; 2]) -> u64;
    fn until(&self, key: K, value: V, deadline: Instant);
    fn sweep(&self, shards: usize) -> usize;
    fn prepared_total(&self, keys: &[K], order: &[usize], ops: usize) -> u64;
    fn verify(&self, key: &K, id: u64, present: bool);
    fn len(&self) -> usize;
}
struct Baseline<K, V, S>(nazo_state::Store<K, V, S>);
struct Filter<K, V, S>(baseline_hash_filter::Store<K, V, S>);
macro_rules! engine {
    ($wrapper:ident, $module:ident) => {
        impl<K: Key, V: Payload, S: Seeded> Engine<K, V, S> for $wrapper<K, V, S> {
            fn new(capacity: usize, shards: usize, hasher: S) -> Self {
                Self($module::Store::with_hasher_and_shards(
                    capacity, shards, hasher,
                ))
            }
            #[inline]
            fn read(&self, key: &K) -> Option<u64> {
                self.0.read(key, |v| v.map(Payload::word))
            }
            #[inline]
            fn insert(&self, key: K, value: V) -> Option<V> {
                self.0.insert(key, value)
            }
            #[inline]
            fn update(&self, key: K, value: V) -> u64 {
                self.0.update(key, |e| {
                    let old = e.unwrap().value.word();
                    ($module::Change::set(value), old)
                })
            }
            #[inline]
            fn remove(&self, key: &K) -> Option<V> {
                self.0.remove(key)
            }
            #[inline]
            fn tx2(&self, keys: [K; 2], values: [V; 2]) -> u64 {
                self.0
                    .transaction(keys, |entries| {
                        let sum = entries[0]
                            .unwrap()
                            .value
                            .word()
                            .wrapping_add(entries[1].unwrap().value.word());
                        (values.map($module::Change::set), sum)
                    })
                    .unwrap()
            }
            fn until(&self, key: K, value: V, deadline: Instant) {
                drop(self.0.insert_until(key, value, deadline));
            }
            fn sweep(&self, shards: usize) -> usize {
                self.0.sweep(shards).removed
            }
            fn prepared_total(&self, keys: &[K], order: &[usize], ops: usize) -> u64 {
                // Includes the allocation, hashing, routing and destruction of
                // the handle vector, then ops current-value/deadline lookups.
                let handles: Vec<_> = keys.iter().map(|k| self.0.prepare_read(k)).collect();
                let mut sum = 0u64;
                for &id in order.iter().cycle().take(ops) {
                    sum = sum.wrapping_add(handles[id].read(|v| v.unwrap().word()));
                }
                sum
            }
            fn verify(&self, key: &K, id: u64, present: bool) {
                self.0.read(key, |v| {
                    assert_eq!(v.is_some(), present);
                    if let Some(value) = v {
                        assert_eq!(value.id(), id);
                        assert!(value.valid());
                    }
                });
            }
            fn len(&self) -> usize {
                self.0.resident_len()
            }
        }
    };
}
engine!(Baseline, nazo_state);
engine!(Filter, baseline_hash_filter);

fn expected(order: &[usize], ops: usize, offset: usize) -> u64 {
    (0..ops).fold(0u64, |s, i| {
        s.wrapping_add(expected_word((order[i % order.len()] + offset) as u64))
    })
}
fn phase(
    ctx: &Context<'_>,
    name: &str,
    ops: usize,
    tail: bool,
    len: usize,
    mut f: impl FnMut(usize) -> u64,
) -> u64 {
    let mut latencies = if tail {
        Vec::with_capacity(ops)
    } else {
        Vec::new()
    };
    let (sum, wall, cpu) = measure(|| {
        let mut sum = 0u64;
        for i in 0..ops {
            if tail {
                let start = Instant::now();
                let word = black_box(f(black_box(i)));
                let elapsed = start.elapsed().as_nanos() as u64;
                latencies.push(elapsed);
                sum = sum.wrapping_add(word);
            } else {
                sum = sum.wrapping_add(black_box(f(black_box(i))));
            }
        }
        sum
    });
    ctx.row(name, ops, wall, cpu, sum, len, usize::MAX, usize::MAX);
    if tail {
        latencies.sort_unstable();
        let q = |a: usize, b: usize| latencies[(ops * a).div_ceil(b) - 1];
        print!(
            "{{\"kind\":\"tail\",\"phase\":\"{name}\",\"samples\":{ops},\"p50_ns\":{},\"p95_ns\":{},\"p99_ns\":{},\"p999_ns\":{},\"max_ns\":{},\"histogram_ns\":[",
            q(1, 2),
            q(95, 100),
            q(99, 100),
            q(999, 1000),
            latencies[ops - 1]
        );
        let mut first = true;
        let mut i = 0;
        while i < ops {
            let t = latencies[i];
            let mut end = i + 1;
            while end < ops && latencies[end] == t {
                end += 1;
            }
            if !first {
                print!(",");
            }
            first = false;
            print!("[{t},{}]", end - i);
            i = end;
        }
        println!("]}}");
    }
    sum
}

fn run<K: Key, V: Payload, S: Seeded, E: Engine<K, V, S>>(
    ctx: &Context<'_>,
    ops: usize,
    shards: usize,
    tail: bool,
) {
    let n = ctx.n;
    let order = permutation(n, ctx.seed);
    let (store, wall, cpu) = measure(|| {
        let store = E::new(n, shards, S::seeded(ctx.seed));
        for &id in &order {
            assert!(
                store
                    .insert(K::make(id as u64), V::make(id as u64))
                    .is_none()
            );
        }
        store
    });
    ctx.row(
        "engine_build",
        n,
        wall,
        cpu,
        n as u64,
        store.len(),
        usize::MAX,
        usize::MAX,
    );
    let hit: Vec<K> = (0..n).map(|i| K::make(i as u64)).collect();
    let miss: Vec<K> = (n..2 * n).map(|i| K::make(i as u64)).collect();
    for (id, key) in hit.iter().enumerate() {
        store.verify(key, id as u64, true);
    }
    let sum = phase(ctx, "clock_control", ops, tail, store.len(), |i| i as u64);
    assert_eq!(sum, (0..ops as u64).sum());
    let mut trace = order.iter().copied().cycle();
    let sum = phase(ctx, "read_hit", ops, tail, store.len(), |_| {
        store.read(black_box(&hit[trace.next().unwrap()])).unwrap()
    });
    assert_eq!(sum, expected(&order, ops, 0));
    let mut trace = order.iter().copied().cycle();
    let sum = phase(ctx, "read_miss", ops, tail, store.len(), |_| {
        assert!(
            store
                .read(black_box(&miss[trace.next().unwrap()]))
                .is_none()
        );
        0
    });
    assert_eq!(sum, 0);
    for (name, write_every) in [("mixed95", 20), ("mixed50", 2)] {
        let mut trace = order.iter().copied().cycle();
        let sum = phase(ctx, name, ops, tail, store.len(), |i| {
            let id = trace.next().unwrap();
            if i % write_every == 0 {
                store.update(K::make(id as u64), V::make(id as u64))
            } else {
                store.read(black_box(&hit[id])).unwrap()
            }
        });
        assert_eq!(sum, expected(&order, ops, 0));
    }
    let txops = ops / 4;
    let mut trace = order.iter().copied().cycle();
    let sum = phase(ctx, "tx2", txops, tail, store.len(), |_| {
        let a = trace.next().unwrap();
        let b = trace.next().unwrap();
        store.tx2(
            [K::make(a as u64), K::make(b as u64)],
            [V::make(a as u64), V::make(b as u64)],
        )
    });
    let expected_tx = (0..txops).fold(0u64, |s, i| {
        s.wrapping_add(expected_word(order[(i * 2) % n] as u64))
            .wrapping_add(expected_word(order[(i * 2 + 1) % n] as u64))
    });
    assert_eq!(sum, expected_tx);
    // Prepared-read construction is a whole batch, not a sample of cheap reuse.
    let (sum, wall, cpu) = measure(|| store.prepared_total(&hit, &order, ops));
    assert_eq!(sum, expected(&order, ops, 0));
    ctx.row(
        "prepared_total",
        ops,
        wall,
        cpu,
        sum,
        store.len(),
        usize::MAX,
        usize::MAX,
    );
    let sum = phase(ctx, "churn_owned", n, tail, store.len(), |i| {
        let id = order[i];
        let old = store.remove(black_box(&hit[id])).unwrap();
        let word = old.word();
        drop(old);
        assert!(
            store
                .insert(K::make((id + n) as u64), V::make((id + n) as u64))
                .is_none()
        );
        word
    });
    assert_eq!(sum, expected(&order, n, 0));
    assert_eq!(store.len(), n);
    for (i, key) in miss.iter().enumerate() {
        store.verify(key, (n + i) as u64, true);
    }
    for key in &hit {
        assert!(store.read(key).is_none());
    }

    // Native deadlines remain exact; only 1/8 of keys require clock reads.
    let timed = n / 8;
    let future = Instant::now() + Duration::from_secs(3600);
    for id in n..n + timed {
        store.until(K::make(id as u64), V::make(id as u64), future);
    }
    let mut trace = order.iter().copied().cycle();
    let sum = phase(ctx, "ttl_live", ops, tail, store.len(), |_| {
        store.read(black_box(&miss[trace.next().unwrap()])).unwrap()
    });
    assert_eq!(sum, expected(&order, ops, n));
    let past = Instant::now() - Duration::from_secs(1);
    for id in n..n + timed {
        store.until(K::make(id as u64), V::make(id as u64), past);
    }
    let mut trace = order.iter().copied().cycle();
    let sum = phase(ctx, "ttl_expired", ops, tail, store.len(), |_| {
        store
            .read(black_box(&miss[trace.next().unwrap()]))
            .unwrap_or(0)
    });
    let exp = (0..ops).fold(0u64, |s, i| {
        let id = order[i % n];
        if id < timed {
            s
        } else {
            s.wrapping_add(expected_word((n + id) as u64))
        }
    });
    assert_eq!(sum, exp);
    let (removed, wall, cpu) = measure(|| store.sweep(shards));
    assert_eq!(removed, timed);
    ctx.row(
        "sweep",
        n,
        wall,
        cpu,
        removed as u64,
        store.len(),
        usize::MAX,
        usize::MAX,
    );
    for (i, key) in miss.iter().enumerate() {
        store.verify(key, (n + i) as u64, i >= timed);
    }
    assert_eq!(store.len(), n - timed);
    let (_, wall, cpu) = measure(|| drop(store));
    ctx.row(
        "engine_destroy",
        n - timed,
        wall,
        cpu,
        (n - timed) as u64,
        0,
        0,
        0,
    );
}
fn mode<K: Key, V: Payload, S: Seeded>(ctx: &Context<'_>, ops: usize, shards: usize, tail: bool) {
    match ctx.map {
        "baseline" => run::<K, V, S, Baseline<K, V, S>>(ctx, ops, shards, tail),
        "filter" => run::<K, V, S, Filter<K, V, S>>(ctx, ops, shards, tail),
        _ => panic!("unknown engine"),
    }
}
fn types<S: Seeded>(ctx: &Context<'_>, ops: usize, shards: usize, tail: bool) {
    match (ctx.key, ctx.value) {
        ("u64", "owned64") => mode::<u64, Owned, S>(ctx, ops, shards, tail),
        ("bytes64", "owned64") => mode::<Bytes<64, true>, Owned, S>(ctx, ops, shards, tail),
        ("bytes256", "owned64") => mode::<Bytes<256, true>, Owned, S>(ctx, ops, shards, tail),
        ("front256", "owned64") => mode::<Bytes<256, false>, Owned, S>(ctx, ops, shards, tail),
        ("bytes1024", "owned64") => mode::<Bytes<1024, true>, Owned, S>(ctx, ops, shards, tail),
        ("u64", "inline256") => mode::<u64, Large, S>(ctx, ops, shards, tail),
        _ => panic!("unsupported engine case"),
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    assert_eq!(
        a.len(),
        10,
        "enginebench MODE HASHER KEY VALUE N OPS SEED SHARDS batch|tail"
    );
    let ctx = Context {
        map: &a[1],
        hasher: &a[2],
        key: &a[3],
        value: &a[4],
        n: a[5].parse().unwrap(),
        seed: a[7].parse().unwrap(),
        shards: a[8].parse().unwrap(),
        sampling: &a[9],
    };
    let ops = a[6].parse().unwrap();
    let shards = a[8].parse().unwrap();
    assert!(ctx.n >= 8 && ops >= 4);
    let tail = match a[9].as_str() {
        "batch" => false,
        "tail" => true,
        _ => panic!("unknown sampling"),
    };
    match ctx.hasher {
        "fold" => types::<Fold>(&ctx, ops, shards, tail),
        "sip" => types::<Sip>(&ctx, ops, shards, tail),
        _ => panic!("unknown hasher"),
    }
}
