//! Same-binary ordinary native dictionaries. No per-operation instrumentation.
use minimum_storage_controls::{Cached, Dictionary, Direct, LazyCached, Lean};
use minimum_storage_harness::{
    Bytes, Context, Fold, Key, Large, Owned, Payload, Seeded, Sip, expected_word, measure,
    permutation,
};
use std::hint::black_box;

#[inline]
fn read_sum<K: Key, V: Payload, S: Seeded, M: Dictionary<K, V, S>>(
    map: &M,
    keys: &[K],
    order: &[usize],
    ops: usize,
    expected_hit: bool,
) -> u64 {
    let mut sum = 0u64;
    for &id in order.iter().cycle().take(ops) {
        let key = black_box(&keys[id]);
        let word = map.read(key, |v| v.map(Payload::word));
        if expected_hit {
            sum = sum.wrapping_add(word.expect("missing live key"));
        } else {
            assert!(word.is_none(), "false positive");
        }
    }
    sum
}
fn expected(order: &[usize], ops: usize, offset: usize) -> u64 {
    (0..ops).fold(0u64, |s, i| {
        s.wrapping_add(expected_word((order[i % order.len()] + offset) as u64))
    })
}
fn verify<K: Key, V: Payload, S: Seeded, M: Dictionary<K, V, S>>(
    map: &M,
    keys: &[K],
    first: usize,
    count: usize,
) {
    assert_eq!(map.len(), count);
    for (i, key) in keys.iter().take(count).enumerate() {
        map.read(key, |v| {
            let value = v.expect("final-state missing key");
            assert_eq!(value.id(), (first + i) as u64);
            assert!(value.valid(), "payload bytes corrupted");
        });
    }
}

fn run<K: Key, V: Payload, S: Seeded, M: Dictionary<K, V, S>>(context: &Context<'_>, ops: usize) {
    let n = context.n;
    let hasher = S::seeded(context.seed);
    let order = permutation(n, context.seed);
    println!(
        "{{\"kind\":\"layout\",\"record_size\":{},\"key_size\":{},\"value_size\":{}}}",
        M::record_size(),
        size_of::<K>(),
        size_of::<V>()
    );

    // Includes map allocation, key allocation and value construction.
    let ((mut map, checksum), wall, cpu) = measure(|| {
        let mut map = M::new(n, hasher.clone());
        let mut sum = 0u64;
        for &id in &order {
            assert!(map.insert(K::make(id as u64), V::make(id as u64)).is_none());
            sum = sum.wrapping_add(expected_word(id as u64));
        }
        (map, sum)
    });
    context.row(
        "reserved_build",
        n,
        wall,
        cpu,
        checksum,
        map.len(),
        map.capacity(),
        map.allocation_size(),
    );
    let hit: Vec<K> = (0..n).map(|i| K::make(i as u64)).collect();
    let miss: Vec<K> = (n..2 * n).map(|i| K::make(i as u64)).collect();
    verify::<K, V, S, M>(&map, &hit, 0, n);

    // One full warmup, not part of throughput. Independent queries expose MLP.
    assert_eq!(
        read_sum::<K, V, S, M>(&map, &hit, &order, n, true),
        checksum
    );
    for (phase, keys, found) in [("hit", &hit, true), ("miss", &miss, false)] {
        let (sum, wall, cpu) = measure(|| read_sum::<K, V, S, M>(&map, keys, &order, ops, found));
        assert_eq!(sum, if found { expected(&order, ops, 0) } else { 0 });
        context.row(
            phase,
            ops,
            wall,
            cpu,
            sum,
            map.len(),
            map.capacity(),
            map.allocation_size(),
        );
    }
    let (hash_sum, wall, cpu) = measure(|| {
        let mut sum = 0u64;
        for &id in order.iter().cycle().take(ops) {
            sum = sum.wrapping_add(hasher.hash_one(black_box(&hit[id])));
        }
        sum
    });
    context.row(
        "hash_only",
        ops,
        wall,
        cpu,
        hash_sum,
        map.len(),
        map.capacity(),
        map.allocation_size(),
    );

    // Replacement owns a fresh native payload, but no new caller Key allocation.
    let mut replacement_keys: Vec<Option<K>> = (0..n).map(|i| Some(K::make(i as u64))).collect();
    let (sum, wall, cpu) = measure(|| {
        let mut sum = 0u64;
        for &id in &order {
            let old = map
                .insert(replacement_keys[id].take().unwrap(), V::make(id as u64))
                .unwrap();
            sum = sum.wrapping_add(old.word());
            drop(old);
        }
        sum
    });
    assert_eq!(sum, checksum);
    drop(replacement_keys);
    context.row(
        "replace",
        n,
        wall,
        cpu,
        sum,
        map.len(),
        map.capacity(),
        map.allocation_size(),
    );

    // Exactly n removals plus n genuinely new-key insertions. Query and incoming
    // Key construction is outside this table-focused interval; owned Value
    // construction and all removed-key/value destruction remain inside.
    let mut incoming: Vec<Option<K>> = (n..2 * n).map(|i| Some(K::make(i as u64))).collect();
    let (sum, wall, cpu) = measure(|| {
        let mut sum = 0u64;
        for &id in &order {
            let old = map.remove(black_box(&hit[id])).unwrap();
            sum = sum.wrapping_add(old.word());
            drop(old);
            assert!(
                map.insert(incoming[id].take().unwrap(), V::make((id + n) as u64))
                    .is_none()
            );
        }
        sum
    });
    assert_eq!(sum, checksum);
    drop(incoming);
    context.row(
        "churn_new",
        n,
        wall,
        cpu,
        sum,
        map.len(),
        map.capacity(),
        map.allocation_size(),
    );
    verify::<K, V, S, M>(&map, &miss, n, n);
    for (phase, keys, found) in [
        ("hit_after_churn", &miss, true),
        ("miss_after_churn", &hit, false),
    ] {
        let (sum, wall, cpu) = measure(|| read_sum::<K, V, S, M>(&map, keys, &order, ops, found));
        assert_eq!(sum, if found { expected(&order, ops, n) } else { 0 });
        context.row(
            phase,
            ops,
            wall,
            cpu,
            sum,
            map.len(),
            map.capacity(),
            map.allocation_size(),
        );
    }
    // Churn can already have grown the table. Request beyond its current
    // capacity so this event cannot silently become a no-op.
    let additional = map.capacity() + 1;
    println!(
        "{{\"kind\":\"reserve_request\",\"additional\":{additional},\"before_capacity\":{},\"before_table_bytes\":{}}}",
        map.capacity(),
        map.allocation_size()
    );
    let (_, wall, cpu) = measure(|| map.reserve(additional));
    context.row(
        "reserve",
        1,
        wall,
        cpu,
        n as u64,
        map.len(),
        map.capacity(),
        map.allocation_size(),
    );
    verify::<K, V, S, M>(&map, &miss, n, n);
    let keep = n / 8;
    let (sum, wall, cpu) = measure(|| {
        let mut sum = 0u64;
        for key in &miss[keep..] {
            sum = sum.wrapping_add(map.remove(key).unwrap().word());
        }
        sum
    });
    let deleted = (keep..n).fold(0u64, |s, i| s.wrapping_add(expected_word((i + n) as u64)));
    assert_eq!(sum, deleted);
    context.row(
        "delete_7of8",
        n - keep,
        wall,
        cpu,
        sum,
        map.len(),
        map.capacity(),
        map.allocation_size(),
    );
    let (_, wall, cpu) = measure(|| map.shrink_to_fit());
    context.row(
        "shrink",
        1,
        wall,
        cpu,
        keep as u64,
        map.len(),
        map.capacity(),
        map.allocation_size(),
    );
    verify::<K, V, S, M>(&map, &miss, n, keep);
    let (_, wall, cpu) = measure(|| drop(map));
    context.row("destroy", keep, wall, cpu, keep as u64, 0, 0, 0);
    drop(hit);
    drop(miss);

    // Complete lifetime from an empty table: input creation, table growth and
    // destruction are all charged. Retained query fixtures have been dropped.
    let ((map, sum), wall, cpu) = measure(|| {
        let mut map = M::new(0, hasher);
        let mut sum = 0u64;
        for &id in &order {
            assert!(map.insert(K::make(id as u64), V::make(id as u64)).is_none());
            sum = sum.wrapping_add(expected_word(id as u64));
        }
        (map, sum)
    });
    assert_eq!(sum, checksum);
    assert_eq!(map.len(), n);
    for &id in &order {
        map.read(&K::make(id as u64), |v| {
            let v = v.unwrap();
            assert_eq!(v.id(), id as u64);
            assert!(v.valid());
        });
    }
    context.row(
        "natural_build",
        n,
        wall,
        cpu,
        sum,
        map.len(),
        map.capacity(),
        map.allocation_size(),
    );
    let (_, wall, cpu) = measure(|| drop(map));
    context.row("natural_destroy", n, wall, cpu, n as u64, 0, 0, 0);
}

fn mode<K: Key, V: Payload, S: Seeded>(ctx: &Context<'_>, ops: usize) {
    match ctx.map {
        "direct" => run::<K, V, S, Direct<K, V, S>>(ctx, ops),
        "lean" => run::<K, V, S, Lean<K, V, S>>(ctx, ops),
        "cached" => run::<K, V, S, Cached<K, V, S, true, false>>(ctx, ops),
        "filtered" => run::<K, V, S, Cached<K, V, S, true, true>>(ctx, ops),
        "recompute" => run::<K, V, S, Cached<K, V, S, false, true>>(ctx, ops),
        "lazy" => run::<K, V, S, LazyCached<K, V, S, false>>(ctx, ops),
        _ => panic!("unknown map"),
    }
}
fn types<S: Seeded>(ctx: &Context<'_>, ops: usize) {
    match (ctx.key, ctx.value) {
        ("u64", "owned64") => mode::<u64, Owned, S>(ctx, ops),
        ("bytes16", "owned64") => mode::<Bytes<16, true>, Owned, S>(ctx, ops),
        ("bytes64", "owned64") => mode::<Bytes<64, true>, Owned, S>(ctx, ops),
        ("bytes256", "owned64") => mode::<Bytes<256, true>, Owned, S>(ctx, ops),
        ("bytes1024", "owned64") => mode::<Bytes<1024, true>, Owned, S>(ctx, ops),
        ("front256", "owned64") => mode::<Bytes<256, false>, Owned, S>(ctx, ops),
        ("u64", "inline256") => mode::<u64, Large, S>(ctx, ops),
        ("u64", "boxed256") => mode::<u64, Box<Large>, S>(ctx, ops),
        ("bytes64", "inline256") => mode::<Bytes<64, true>, Large, S>(ctx, ops),
        ("bytes64", "boxed256") => mode::<Bytes<64, true>, Box<Large>, S>(ctx, ops),
        _ => panic!("unsupported key/value case"),
    }
}
fn main() {
    let a: Vec<String> = std::env::args().collect();
    assert_eq!(a.len(), 8, "mapbench MODE HASHER KEY VALUE N OPS SEED");
    let ctx = Context {
        map: &a[1],
        hasher: &a[2],
        key: &a[3],
        value: &a[4],
        n: a[5].parse().unwrap(),
        seed: a[7].parse().unwrap(),
        shards: 0,
        sampling: "batch",
    };
    assert!(ctx.n >= 8);
    let ops = a[6].parse().unwrap();
    match ctx.hasher {
        "fold" => types::<Fold>(&ctx, ops),
        "sip" => types::<Sip>(&ctx, ops),
        _ => panic!("unknown hasher"),
    }
}
