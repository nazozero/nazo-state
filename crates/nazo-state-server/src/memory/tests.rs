use super::*;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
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
