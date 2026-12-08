use nazo_core_candidate::{Edit, Engine};
use std::collections::BTreeMap;

#[test]
fn variable_extents_aliases_ttl_promotion_and_deep_freezes() {
    let db = Engine::with_shards(1);
    let mut model = BTreeMap::new();
    let mut seed = 0x60a53b7e3u64;
    let mut versions = Vec::new();
    let key = |n: u64| {
        if n == 0 {
            return Vec::new();
        }
        let mut k = n.to_le_bytes().to_vec();
        k.resize(8 + (n as usize % 27), 0);
        k
    };
    for step in 0..16000u32 {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        let k = key(seed % 240);
        match seed >> 61 {
            0 => {
                let actual = db.remove(&k).unwrap().map(|v| v.into_vec());
                assert_eq!(actual, model.remove(&k).map(|(v, _)| v));
            }
            1 | 2 => {
                let deadline = if step % 2 == 0 { u64::MAX } else { 0 };
                db.update(&k, |seen| {
                    Ok((
                        if seen.is_some() {
                            Edit::Deadline(deadline)
                        } else {
                            Edit::Keep
                        },
                        (),
                    ))
                })
                .unwrap();
                if let Some((_, d)) = model.get_mut(&k) {
                    *d = deadline;
                }
            }
            3 => {
                if let Some((v, _)) = model.get_mut(&k) {
                    let v: &mut Vec<u8> = v;
                    if !v.is_empty() {
                        let off = step as usize % v.len();
                        v[off] = 255;
                        db.update(&k, |_| {
                            Ok((
                                Edit::Patch {
                                    offset: off,
                                    bytes: vec![255],
                                },
                                (),
                            ))
                        })
                        .unwrap();
                    }
                }
            }
            _ => {
                let n = (seed >> 12) as usize % 37;
                let v = vec![step as u8; n];
                let d = if seed & 16 == 0 { u64::MAX } else { 0 };
                db.put_bytes(&k, &v, d).unwrap();
                model.insert(k.clone(), (v, d));
            }
        }
        if step % 2000 == 0 {
            versions.push((db.snapshot().unwrap(), model.clone()));
        }
    }
    for (cut, old) in versions {
        let mut observed = BTreeMap::new();
        cut.visit(|k, v, d| {
            assert!(observed.insert(k.to_vec(), (v.to_vec(), d)).is_none());
        });
        assert_eq!(observed, old);
    }
    db.read_many(&[&key(0), &key(0)], |r| {
        assert_eq!(r[0].map(|e| e.value), r[1].map(|e| e.value))
    })
    .unwrap();
}
