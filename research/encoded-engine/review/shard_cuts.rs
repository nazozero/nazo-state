use nazo_state::sharded_bytes::{MemoryShard, ShardState};
use std::{collections::BTreeMap, sync::Arc};
fn next(s: &mut u64) -> usize {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    (*s >> 19) as usize
}
fn main() {
    let keys: Vec<Vec<u8>> = (0..70u8)
        .map(|n| {
            if n == 0 {
                return vec![];
            }
            let lens = [1, 2, 15, 16, 17, 18, 63, 87, 128, 321, 777];
            vec![n; lens[usize::from(n) % lens.len()]]
        })
        .collect();
    let mut rng = 871231u64;
    let mut updates = 0;
    let mut complete = 0;
    let mut abort = 0;
    let mut table = MemoryShard::default();
    let mut live = BTreeMap::new();
    for cut in 0..3000 {
        for phase in 0..2 {
            if phase == 1 {
                table.begin_snapshot();
            }
            let old = live.clone();
            let mut out = vec![];
            loop {
                let changes = next(&mut rng) % 14;
                for _ in 0..changes {
                    let k = &keys[next(&mut rng) % keys.len()];
                    let value = (next(&mut rng) % 10 < 6)
                        .then(|| Arc::new(next(&mut rng).to_le_bytes().to_vec()));
                    if let Some(ref v) = value {
                        live.insert(k.clone(), v.clone());
                    } else {
                        live.remove(k);
                    }
                    table.apply(Arc::from(k.as_slice()), value);
                    updates += 1;
                }
                if phase == 0 {
                    break;
                }
                let done = table.snapshot_chunk(1 + next(&mut rng) % 5, &mut out);
                if done {
                    let mut actual = BTreeMap::new();
                    for (k, v) in out {
                        assert!(actual.insert(k.to_vec(), v).is_none());
                    }
                    assert_eq!(old, actual, "wrong cut {cut}");
                    assert!(table.snapshot_chunk(1, &mut vec![]));
                    drop(table.end_snapshot());
                    complete += 1;
                    break;
                }
                if next(&mut rng) % 99 == 0 {
                    drop(table.end_snapshot());
                    abort += 1;
                    break;
                }
            }
            for k in &keys {
                assert_eq!(table.get(k), live.get(k).map(|v| v.as_slice()));
            }
        }
    }
    println!(
        "{updates} mutations, {complete} verified point-in-time cuts, {abort} aborted cuts, {} live rows",
        live.len()
    );
}
