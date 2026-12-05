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

#[test]
fn widening_and_sweeping_preserve_each_deadline() {
    let db = ByteStore::new(1);
    let now = Instant::now();
    let later = now + std::time::Duration::from_secs(60);
    db.put(b"a", b"a", Some(later)).unwrap();
    db.put(b"b", &[2; 75], Some(later)).unwrap();
    db.put(b"c", &[3; 90], Some(now)).unwrap();
    assert!(!db.expire_if(b"c", None, |_| panic!("expired key")).unwrap());
    assert!(
        !db.expire_if(b"missing", None, |_| panic!("absent key"))
            .unwrap()
    );
    assert!(
        !db.expire_if(b"a", None, |old| {
            assert_eq!(old, Some(later));
            false
        })
        .unwrap()
    );
    assert!(db.expire_if(b"b", None, |old| old == Some(later)).unwrap());
    db.sweep().unwrap();
    assert_eq!(db.get_owned(b"b").unwrap(), [2; 75]);
    assert!(db.take(b"c").is_none());
    let h = db.hash.hash_one(b"c".as_slice());
    assert!(db.shards[0].table.read().find(h, b"c").is_none());
    assert_eq!(db.take(b"a").unwrap(), b"a");
}
