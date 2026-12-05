use super::*;
use std::sync::Barrier;
use std::thread;

#[test]
fn multiple_keys_are_visible_as_one_revision_including_duplicates() {
    let m = ByteStore::new(8);
    let first = b"a".to_vec();
    let second = (0u64..)
        .map(|x| x.to_le_bytes().to_vec())
        .find(|k| {
            m.shard_id(m.hash.hash_one(k.as_slice()))
                != m.shard_id(m.hash.hash_one(first.as_slice()))
        })
        .unwrap();
    let write = |i: u64| {
        let v = i.to_be_bytes();
        m.replace_many([(first.as_slice(), &[9][..]), (&second, &v), (&first, &v)].into_iter())
            .unwrap()
    };
    write(0);
    let gate = Barrier::new(3);
    thread::scope(|s| {
        s.spawn(|| {
            gate.wait();
            for i in 1..5000 {
                write(i);
            }
        });
        for _ in 0..2 {
            s.spawn(|| {
                gate.wait();
                for _ in 0..5000 {
                    m.read_many_dyn(&[&second, &first, &second], |v| {
                        assert!(v[0].is_some());
                        assert_eq!(v[0], v[1]);
                        assert_eq!(v[1], v[2]);
                    })
                    .unwrap();
                }
            });
        }
    });
    assert!(
        m.replace_many(std::iter::repeat_n(
            (first.as_slice(), &[][..]),
            MAX_WRITE_KEYS + 1
        ))
        .is_err()
    );
    assert!(
        m.read_many_dyn(&[first.as_slice(); MAX_READ_KEYS + 1], |_| ())
            .is_err()
    );
    assert_eq!(
        m.remove_many(vec![first.clone(), first, second]).unwrap(),
        2
    );
}

#[test]
fn owned_take_preserves_heap_allocation_and_key_boundaries() {
    let db = crate::Store::bytes();
    for n in [0, 16, 17, 254, 255, 256, 1024] {
        let key = vec![0xff; n];
        let value = vec![0xa6; 16384];
        db.set(&key, &value);
        let ptr = db.get(&key, |v| v.unwrap().as_ptr()).unwrap();
        let out = db.take(&key).unwrap();
        assert_eq!(out.as_ptr(), ptr);
        assert_eq!(out, value);
        assert!(db.take(&key).is_none());
        db.put(&key, &value, Some(Instant::now())).unwrap();
        assert!(db.take(&key).is_none());
        db.set(&key, b"");
        assert_eq!(db.get_owned(&key), Some(Vec::new()));
    }
}
