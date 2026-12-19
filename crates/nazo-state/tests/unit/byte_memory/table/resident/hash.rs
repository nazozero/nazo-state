use super::*;
use crate::native::{HashCondition, HashDeadline, HashExpireCondition, Native};
#[test]
fn timed_hash_single_and_repeated_edits_agree_across_sizes() {
    use HashExpireCondition::{Always, Nx};
    for n in [8, 63, 64, 128, 256] {
        let db = ByteStore::new(4);
        let api = Native::new(&db);
        let keys: Vec<_> = (0u32..n).map(u32::to_be_bytes).collect();
        let pairs: Vec<_> = keys
            .iter()
            .map(|k| (k.as_slice(), b"value".as_slice()))
            .collect();
        api.hset_multiple(b"h", &pairs).unwrap();
        let name = pairs[n as usize / 2].0;
        let at = 2_000_000_000_000;
        assert_eq!(api.hfield_expire(b"h", &[name], Some(at), Nx).unwrap(), [1]);
        assert_eq!(
            api.hfield_expire(b"h", &[name], Some(at + 1), Nx).unwrap(),
            [0]
        );
        assert_eq!(
            api.hfield_ttls(b"h", &[name], true, false).unwrap(),
            [at as i64]
        );
        assert_eq!(
            api.hfield_expire(b"h", &[name], Some(at + 2), Always)
                .unwrap(),
            [1]
        );
        assert_eq!(
            api.hfield_ttls(b"h", &[name, pairs[0].0], true, false)
                .unwrap(),
            [(at + 2) as i64, -1]
        );
        assert_eq!(
            api.hfield_expire(b"h", &[name, name], None, Always)
                .unwrap(),
            [1, -1]
        );
        assert_eq!(
            api.hfield_expire(b"h", &[name], Some(1), Always).unwrap(),
            [2]
        );
        assert_eq!(
            api.hfield_expire(b"h", &[name], Some(at), Always).unwrap(),
            [-2]
        );
    }
}

#[test]
fn uniform_lookup_matches_binary_search_on_hits_gaps_and_prefix_ties() {
    for count in [1, 2, 3, INITIAL_ITEMS, MAX_ITEMS] {
        for scale in [1, 23, u64::MAX / (count.max(2) - 1) as u64] {
            let mut names: Vec<_> = (0..count)
                .map(|i| (i as u64 * scale).to_be_bytes().to_vec())
                .collect();
            for tied in [false, true] {
                if tied {
                    for name in &mut names {
                        name.splice(..0, [0; 8]);
                    }
                }
                let mut leaf = HashLeaf {
                    offsets: Offsets::Stride {
                        width: 20,
                        count: 0,
                    },
                    ..Default::default()
                };
                for name in &names {
                    leaf.push(name, &[0; 16][name.len()..]);
                }
                for name in &names {
                    for probe in [
                        name.clone(),
                        name[..name.len() - 1].to_vec(),
                        [name.as_slice(), &[0]].concat(),
                    ] {
                        let word = prefix(&probe);
                        if word <= leaf.high {
                            let got = leaf.search_uniform(count, &probe, word, |i| leaf.pair(i).0);
                            assert_eq!(got, names.binary_search(&probe));
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn uniform_records_can_split_shrink_and_change_width() {
    let mut leaf = HashLeaf {
        offsets: Offsets::Stride { width: 8, count: 0 },
        ..Default::default()
    };
    for i in 0..128u8 {
        if i % 2 == 0 {
            leaf.push(&[i], b"abc");
        } else {
            leaf.push(&[i, 0], b"de");
        }
    }
    assert_eq!(leaf.offsets.bytes(), 0);
    let mut tail = leaf.split();
    assert_eq!(tail.pair(0), (&[64][..], &b"abc"[..]));
    tail.write(Ok(0), &[64], None);
    assert_eq!(tail.pair(0), (&[65, 0][..], &b"de"[..]));
    tail.write(Err(0), &[64], Some(b"xyz"));
    assert_eq!(tail.offsets.bytes(), 0);
    tail.write(Ok(0), &[64], Some(b""));
    assert!(matches!(tail.offsets, Offsets::Small(_)));
    assert_eq!(tail.pair(0), (&[64][..], &b""[..]));
    tail.write(Err(1), &[64, 1], Some(&vec![1; 65536]));
    assert!(matches!(tail.offsets, Offsets::Large(_)));
    assert_eq!(tail.pair(2), (&[65, 0][..], &b"de"[..]));
    leaf.write(Ok(0), &[0], Some(&vec![3; 65536]));
    assert!(matches!(leaf.offsets, Offsets::Large(_)));
    assert_eq!(leaf.pair(1), (&[1, 0][..], &b"de"[..]));
}

#[test]
fn positions_promote_before_overflow_and_survive_split() {
    let mut leaf = HashLeaf::default();
    for k in 0..128u8 {
        leaf.push(&[k], b"value");
    }
    let bytes = usize::from(u16::MAX) - leaf.data.len() + 5;
    leaf.write(Ok(0), &[0], Some(&vec![8; bytes]));
    assert!(matches!(leaf.offsets, Offsets::Small(_)));
    leaf.write(Ok(0), &[0], Some(&vec![8; bytes + 1]));
    assert!(matches!(leaf.offsets, Offsets::Large(_)));
    leaf.write(Ok(1), &[1], Some(&vec![3; 65536]));
    assert!(leaf.offsets.at(2) > u16::MAX as usize);
    let right = leaf.split();
    leaf.write(Ok(1), &[1], None);
    for k in 2..128u8 {
        let (name, v) = if k < 64 {
            leaf.pair(k as usize - 1)
        } else {
            right.pair(k as usize - 64)
        };
        assert_eq!(name, &[k]);
        assert_eq!(v, b"value");
    }
}

#[test]
fn sparse_hash_promotes_splits_and_demotes_without_reusing_a_stale_image() {
    for key in [b"h".as_slice(), b"long binary hash key\0\xff"] {
        let db = ByteStore::new(4);
        let api = Native::new(&db);
        let keys: Vec<_> = (0u32..1024).map(u32::to_be_bytes).collect();
        let pairs: Vec<_> = keys
            .iter()
            .map(|k| (k.as_slice(), b"".as_slice()))
            .collect();
        assert_eq!(api.hset_multiple(key, &pairs[..512]).unwrap(), 512);
        for k in keys[512..].iter().rev() {
            assert_eq!(api.hset(key, k, b"extra").unwrap(), 1);
        }
        let stamp = 2_000_000_000_000;
        let names = [keys[10].as_slice(), &keys[733]];
        assert_eq!(
            api.hfield_expire(key, &names, Some(stamp), HashExpireCondition::Nx)
                .unwrap(),
            [1, 1]
        );
        assert_eq!(
            api.hfield_ttls(key, &names, true, false).unwrap(),
            [stamp as i64; 2]
        );
        assert_eq!(
            api.hfield_expire(key, &names[..1], None, HashExpireCondition::Always)
                .unwrap(),
            [1]
        );
        assert!(
            api.hset_ex(
                key,
                &[(names[1], b"new")],
                HashCondition::AllExist,
                HashDeadline::Keep
            )
            .unwrap()
        );
        assert_eq!(
            api.hfield_ttls(key, &names, true, false).unwrap(),
            [-1, stamp as i64]
        );
        assert_eq!(api.hget(key, names[1]).unwrap().unwrap(), b"new");
        db.sweep_native_expiry(&db, 16).unwrap();
        assert_eq!(api.hgetall(key).unwrap().len(), 1024);
        let (hash, id) = db.write_route(key);
        let t = db.shards[id].table.read();
        let h = t.resident_hash(t.find(hash, key).unwrap()).unwrap();
        assert!(h.image.get().is_none());
        assert_eq!(h.storage, h.leaves.iter().map(HashLeaf::cap).sum::<usize>());
        let old = h.borrow_fields().to_vec();
        assert_eq!(
            crate::native::hash::expiry::fields(Some(&old))
                .unwrap()
                .len(),
            1024
        );
        drop(t);
        let del: Vec<_> = keys[3..].iter().map(|k| k.as_slice()).collect();
        assert_eq!(api.hdel(key, &del).unwrap(), 1021);
        assert_eq!(api.hlen(key).unwrap(), 3);
        assert_eq!(api.hget(key, names[1]).unwrap(), None);
        assert_eq!(api.hget(key, &keys[0]).unwrap(), Some(vec![]));
    }
}
