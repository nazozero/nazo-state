use nazo_state::{ByteStore, Codec, MAX_WRITE_KEYS};
use std::{io, sync::Barrier, time::Instant};

#[test]
fn limits_apply_to_input_positions_and_duplicate_keys_use_last_value() -> io::Result<()> {
    let db = ByteStore::new(16);
    assert_eq!(MAX_WRITE_KEYS, 64);
    let keys: Vec<_> = (0..MAX_WRITE_KEYS as u64).map(u64::to_le_bytes).collect();
    let values: Vec<_> = (100..100 + MAX_WRITE_KEYS as u64)
        .map(u64::to_le_bytes)
        .collect();
    for n in 0..=MAX_WRITE_KEYS {
        let pairs: Vec<_> = (0..n)
            .map(|i| (keys[i].as_slice(), values[i].as_slice()))
            .collect();
        db.replace_many_slice(&pairs)?;
        let queries: Vec<_> = keys[..n].iter().rev().map(|k| k.as_slice()).collect();
        db.read_many_dyn(&queries, |entries| {
            for (v, k) in entries.iter().zip(&queries) {
                assert_eq!(
                    u64::decode(v.unwrap()).unwrap(),
                    u64::decode(k).unwrap() + 100
                );
            }
        })?;
        assert_eq!(
            db.remove_many(queries.iter().map(|k| k.to_vec()).collect())?,
            n
        );
    }
    db.replace_many_slice(&[(b"a", b"old"), (b"b", b"b"), (b"a", b"new")])?;
    assert!(
        db.replace_many_slice(&[(b"a".as_slice(), b"newer".as_slice()); 65])
            .is_err()
    );
    assert!(db.remove_many(vec![b"a".to_vec(); 65]).is_err());
    assert_eq!(db.get_owned(b"a").unwrap(), b"new");
    assert_eq!(
        db.remove_many(vec![b"b".to_vec(), b"missing".to_vec(), b"b".to_vec()])?,
        1
    );
    Ok(())
}

#[test]
fn one_and_many_shard_snapshots_observe_one_epoch_or_all_deleted() {
    for shards in [1, 256, 512] {
        let db = ByteStore::new(shards);
        let keys = [
            b"a".as_slice(),
            b"binary\0",
            b"01234567890123456789012345678901234567",
            b"last",
        ];
        let start = Barrier::new(2);
        let midpoint = Barrier::new(2);
        std::thread::scope(|s| {
            s.spawn(|| {
                start.wait();
                for epoch in 1..=6000u64 {
                    let value = epoch.to_le_bytes();
                    let entries = keys.map(|key| (key, &value[..]));
                    db.replace_many_slice(&entries).unwrap();
                    assert_eq!(db.remove_many_borrowed(&keys).unwrap(), keys.len());
                    if epoch == 3000 {
                        midpoint.wait();
                    }
                }
            });
            start.wait();
            let queries: Vec<_> = keys.iter().rev().chain(keys.iter()).copied().collect();
            for n in 0..12000 {
                db.read_many_dyn(&queries, |values| {
                    assert!(values.windows(2).all(|v| v[0] == v[1]))
                })
                .unwrap();
                if n == 6000 {
                    midpoint.wait();
                }
            }
        });
    }
}

#[test]
fn replacing_clears_expiry_and_deleting_counts_only_live_rows() -> io::Result<()> {
    let db = ByteStore::new(4);
    let at = Some(Instant::now());
    db.put(b"a", b"expired", at)?;
    db.put(b"b", b"expired", at)?;
    db.replace_many_slice(&[(b"a", b"live"), (b"c", b"live")])?;
    assert_eq!(db.ttl(b"a"), Some(None));
    assert_eq!(db.ttl(b"b"), None);
    assert_eq!(db.remove_many_borrowed(&[b"b", b"c", b"c", b"d"])?, 1);
    assert_eq!(db.resident_len(), 1);
    assert_eq!(db.remove_many_borrowed(&[b"b", b"c", b"d"])?, 0);
    Ok(())
}
