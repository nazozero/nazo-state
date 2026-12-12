#[test]
fn h_atomic_access_metadata() {
    for shards in [1, 64] {
        let store = ByteStore::new(shards);
        let long = b"long:access:rehash:key:0123456789123456789".as_slice();
        let keys = [b"a".as_slice(), b"b", long];
        for (k, n) in keys.iter().zip([14, 4096, 18]) {
            store.put(k, &vec![44; n], None).unwrap();
        }
        for mode in [AccessMode::Lru, AccessMode::Lrm, AccessMode::Lfu] {
            store.configure_access(config(mode)).unwrap();
            for count in [2, 4, 64, 513] {
                let request: Vec<_> = (0..count)
                    .map(|i| [keys[0], keys[0], keys[1], keys[2], b"unknown"][i % 5])
                    .collect();
                for k in keys {
                    stamp(&store, k, old_word());
                }
                {
                    let _peek = AccessNoTouch::enter();
                    store
                        .read_many_all(&request, |v| assert_eq!(v.len(), count))
                        .unwrap();
                }
                for k in keys {
                    let m = store.key_memory(k).unwrap();
                    assert!(m.idle_seconds >= 10);
                    assert_eq!(m.frequency, 42);
                }
                store
                    .read_many_all(&request, |v| {
                        for (i, x) in v.iter().enumerate() {
                            assert_eq!(
                                x.map(|s| s.len()),
                                [Some(14), Some(14), Some(4096), Some(18), None][i % 5]
                            );
                        }
                    })
                    .unwrap();
                for k in keys {
                    let m = store.key_memory(k).unwrap();
                    let hits = request.iter().filter(|x| **x == k).count();
                    if mode == AccessMode::Lrm || hits == 0 {
                        assert!(m.idle_seconds >= 10);
                    } else {
                        assert!(m.idle_seconds < 3);
                    }
                    let add = if mode == AccessMode::Lfu { hits } else { 0 };
                    assert_eq!(m.frequency, (42 + add).min(255) as u8);
                }
            }
        }
    }
}
