use super::*;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Barrier;
use std::thread;
use std::time::Duration;

#[test]
fn recycling_classes_and_deadlines_preserves_every_byte() {
    let m = Memory::new(1);
    let mut oracle = BTreeMap::new();
    let future = Instant::now() + Duration::from_secs(3600);
    let past = Instant::now();
    let widths = [
        0, 1, 7, 8, 15, 16, 63, 64, 255, 256, 257, 319, 511, 1024, 3500, 4095, 4096, 4097, 16384,
    ];
    for pass in 0..6usize {
        for n in 0..768usize {
            let id = (n * 509 + pass * 29) % 768;
            let k = id.to_be_bytes();
            if pass > 0 && n % 5 == 0 {
                let old = oracle.remove(&k);
                assert_eq!(
                    m.delete(&k).unwrap(),
                    old.is_some_and(|(_v, t)| t != Some(past))
                );
            } else {
                let size = if pass == 0 {
                    64
                } else {
                    widths[(pass + n) % widths.len()]
                };
                let v = vec![(id ^ pass) as u8; size];
                let at = match n % 9 {
                    0 => Some(past),
                    1 | 2 => Some(future),
                    _ => None,
                };
                m.put(&k, &v, at).unwrap();
                oracle.insert(k, (v, at));
            }
        }
        m.sweep().unwrap();
        oracle.retain(|_, (_v, t)| *t != Some(past));
        for n in 0..768usize {
            let key = n.to_be_bytes();
            m.update(&key, |entry| {
                let got = entry.map(|v| (v.value, v.expires_at));
                assert_eq!(got, oracle.get(&key).map(|(v, t)| (v.as_slice(), *t)));
                (Change::Keep, ())
            })
            .unwrap();
        }
    }
    m.put(b"", b"", Some(future)).unwrap();
    let panic = catch_unwind(AssertUnwindSafe(|| {
        m.update::<()>(b"", |_| panic!("callback"))
    }));
    assert!(panic.is_err());
    assert!(!m.expire_if(b"", None, |_| false).unwrap());
    m.update(b"", |e| {
        assert_eq!(e.unwrap().expires_at, Some(future));
        (Change::Keep, ())
    })
    .unwrap();
    assert!(
        m.expire_if(b"", Some(past), |old| old == Some(future))
            .unwrap()
    );
    assert!(m.get(b"", |e| e.is_none()).unwrap());
    m.sweep().unwrap();
    m.put(b"", b"\0\xff", None).unwrap();
    assert!(m.get(b"", |e| e == Some(b"\0\xff")).unwrap());
}

#[test]
fn multiple_keys_are_visible_as_one_revision_including_duplicates() {
    let m = Memory::new(8);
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
