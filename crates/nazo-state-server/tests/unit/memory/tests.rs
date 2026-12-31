use super::*;
use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

#[cfg(not(feature = "search"))]
#[test]
fn borrowed_put_schedules_only_admitted_field_expiry_and_respects_replacements() -> io::Result<()> {
    use nazo_state::native::{catalog, encode_hash_expirations};

    let m = Memory::new(1);
    let fields = [
        (b"f".as_slice(), b"v".as_slice(), Some(1)),
        (b"g", b"w", None),
    ];
    let Change::Put { value, .. } = encode_hash_expirations(fields)? else {
        panic!()
    };
    let Change::Put { value: plain, .. } = encode_hash_expirations([fields[1]])? else {
        panic!()
    };
    let deadline = Some(Instant::now() + Duration::from_secs(3600));
    Engine::put(&m, b"h", &value, deadline)?;
    assert_eq!(m.native_sweep_subexpiry(8)?, 1);
    m.read_entry(b"h", |row| {
        let row = row.unwrap();
        assert_eq!(row.value, plain);
        assert_eq!(row.expires_at, deadline);
    });
    assert_eq!(m.native_sweep_subexpiry(8)?, 0);

    Engine::put(&m, b"h", &value, None)?;
    Engine::put(&m, b"h", b"replacement", None)?;
    m.native_sweep_subexpiry(8)?;
    assert_eq!(
        m.get_owned(b"h").as_deref(),
        Some(b"replacement".as_slice())
    );
    assert_eq!(m.native_sweep_subexpiry(8)?, 0);

    m.set(catalog::SEARCH, b"[[],[],[],1]");
    let error = Engine::put(&m, b"h", &value, None).unwrap_err();
    assert!(catalog::missing_search(&error));
    assert_eq!(
        m.get_owned(b"h").as_deref(),
        Some(b"replacement".as_slice())
    );
    assert_eq!(m.native_sweep_subexpiry(8)?, 0);
    Ok(())
}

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
