use super::*;
use std::collections::BTreeSet;

#[test]
fn covers_continuously_live_keys_during_growth_shrink_and_bank_movement() {
    for shards in [1, 32] {
        let store = ByteStore::new(shards);
        let stable: Vec<_> = (0..700u32)
            .map(|i| {
                let mut key = if i % 3 == 0 { vec![0xff; 80] } else { vec![] };
                key.extend_from_slice(&i.to_le_bytes());
                key
            })
            .collect();
        let extra = |i: u32| [b"transient".as_slice(), &i.to_le_bytes()].concat();
        for (i, k) in stable.iter().enumerate() {
            store.set(k, if i % 3 == 1 { &[0; 512] } else { b"s" });
        }
        store
            .put(b"expired", b"hidden", Some(Instant::now()))
            .unwrap();
        let mut cursor = 0;
        let mut seen = BTreeSet::new();
        let mut next_count = 0;
        loop {
            let next = store
                .scan_keys(cursor, [1, 7, 31, 64][next_count % 4], |key, _| {
                    assert_ne!(key, b"expired");
                    seen.insert(key.to_vec());
                    Ok(true)
                })
                .unwrap();
            next_count += 1;
            assert!(next_count < 4096);
            match next_count {
                1 => (0..2800).for_each(|i| store.set(&extra(i), b"grow")),
                4 => stable
                    .iter()
                    .step_by(2)
                    .for_each(|k| store.set(k, &[7; 700])),
                9 => {
                    (0..2800).for_each(|i| {
                        store.delete(&extra(i)).unwrap();
                    });
                    store.shrink_to_fit();
                }
                _ => {}
            }
            if next == 0 {
                break;
            }
            cursor = next;
        }
        assert!(stable.iter().all(|k| seen.contains(k)));
    }
}
