// Public-API work counter only. Compile once against each engine with Rust 1.100.0.
// Usage: ./distinct baseline|candidate [rounds=1] [lead_ms=1000]
// Identical (u64 round, usize key) inputs use std's fixed DefaultHasher in both
// binaries. This hash is solely a reproducible routing instrument for this probe.
use nazo_state::Store;
use std::collections::hash_map::DefaultHasher;
use std::hash::{BuildHasher, BuildHasherDefault};
use std::time::{Duration, Instant};

type Layout = BuildHasherDefault<DefaultHasher>;
const N: usize = 131_072;
const K: usize = 1_310;
const S: usize = 256;

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let engine = args.get(1).map(String::as_str).expect("baseline|candidate");
    assert!(matches!(engine, "baseline" | "candidate"));
    let rounds: u64 = args.get(2).map_or(1, |s| s.parse().unwrap());
    let lead_ms: u64 = args.get(3).map_or(1_000, |s| s.parse().unwrap());
    println!(
        "engine,round,mode,keys,old_ttl,single_member_shards,multi_member_shards,predicted_examined,examined,removed,next_examined,layout_checksum"
    );
    for round in 0..rounds {
        let layout = Layout::default();
        let shard = |i: usize| ((layout.hash_one((round, i)) >> 32) as usize) & (S - 1);
        let mut entries = [0usize; S];
        let mut chosen = [0usize; S];
        let mut checksum = 0_u64;
        for i in 0..N {
            let s = shard(i);
            entries[s] += 1;
            chosen[s] += usize::from(i < K);
            checksum = checksum.wrapping_mul(31).wrapping_add(s as u64);
        }
        let singles = chosen.iter().filter(|&&n| n == 1).count();
        let multi = chosen.iter().filter(|&&n| n >= 2).count();

        for mode in [
            "distinct-ascending",
            "distinct-descending",
            "tied-renew",
            "tied-keep-one",
            "distinct-keep-one",
        ] {
            let db = Store::with_hasher_and_shards(N, S, Layout::default());
            for i in 0..N {
                db.insert((round, i), i);
            }
            let distinct = mode.starts_with("distinct");
            let keep_one = mode.ends_with("keep-one");
            let near = Instant::now() + Duration::from_millis(lead_ms);
            let far = near + Duration::from_secs(3600);
            // Always publish initial deadlines in key order. Old near+i times
            // are all distinct; tied controls use exactly the same Instant.
            for i in 0..K {
                let offset = if distinct { i as u64 } else { 0 };
                assert!(db.set_expiration(&(round, i), Some(near + Duration::from_nanos(offset))));
            }
            for pos in 0..K {
                let i = if mode == "distinct-descending" {
                    K - 1 - pos
                } else {
                    pos
                };
                if !(keep_one && i == 0) {
                    assert!(db.set_expiration(&(round, i), Some(far)));
                }
            }
            assert!(
                Instant::now() < near,
                "old TTL elapsed during setup; increase lead_ms"
            );
            let boundary = near + Duration::from_nanos(K as u64);
            std::thread::sleep(boundary.saturating_duration_since(Instant::now()));
            let expected: usize = (0..S)
                .filter(|&s| match engine {
                    "baseline" => chosen[s] > 0,
                    // The last old minimum promotes only once. The distinct
                    // successor may already be stale, in either renewal order.
                    _ => (distinct && chosen[s] >= 2) || (keep_one && s == shard(0)),
                })
                .map(|s| entries[s])
                .sum();
            let first = db.sweep(S);
            let next = db.sweep(S);
            assert_eq!(first.shards, S);
            assert_eq!(
                (first.examined, first.removed),
                (expected, usize::from(keep_one))
            );
            assert_eq!((next.examined, next.removed), (0, 0));
            for i in 0..N {
                assert_eq!(
                    db.read(&(round, i), |v| v.copied()),
                    (!(keep_one && i == 0)).then_some(i)
                );
            }
            assert_eq!(db.resident_len(), N - usize::from(keep_one));
            println!(
                "{engine},{round},{mode},{N},{K},{singles},{multi},{expected},{},{},{},{checksum}",
                first.examined, first.removed, next.examined
            );
        }
    }
}
