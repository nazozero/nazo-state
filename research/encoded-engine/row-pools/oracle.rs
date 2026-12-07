use nazo_state::{ByteStore, Change};
use std::collections::HashMap;
use std::time::{Duration, Instant};

fn random(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

#[test]
fn differential_row_lifecycle() {
    let future = Instant::now() + Duration::from_secs(86400);
    let past = Instant::now() - Duration::from_secs(1);
    for shards in [1, 32] {
        let db = ByteStore::new(shards);
        let keys: Vec<Vec<u8>> = (0..257u64)
            .map(|i| {
                let mut k = i.to_le_bytes().to_vec();
                k.resize([8, 10, 16, 24][i as usize % 4], 125);
                k
            })
            .collect();
        let mut model = HashMap::<Vec<u8>, (Vec<u8>, Option<Instant>)>::new();
        let mut seed = 735_901;
        for step in 0..100_000 {
            let i = random(&mut seed) as usize % keys.len();
            let k = &keys[i];
            let size = [
                0, 1, 8, 12, 16, 20, 24, 28, 32, 36, 40, 48, 52, 64, 106, 4096,
            ][random(&mut seed) as usize % 16];
            let salt = random(&mut seed) as u8;
            let v: Vec<_> = (0..size).map(|j| salt.wrapping_add(j as u8)).collect();
            let at = match random(&mut seed) % 3 {
                0 => None,
                1 => Some(future),
                _ => Some(past),
            };
            let set = |m: &mut HashMap<Vec<u8>, (Vec<u8>, Option<Instant>)>| {
                if at == Some(past) {
                    m.remove(k);
                } else {
                    m.insert(k.clone(), (v.clone(), at));
                }
            };
            match random(&mut seed) % 9 {
                0 | 1 => {
                    db.put(k, &v, at).unwrap();
                    set(&mut model);
                }
                2 => {
                    let want = model.get(k).map(|(v, at)| (v.as_slice(), *at));
                    db.update(k, |old| {
                        assert_eq!(old.map(|e| (e.value, e.expires_at)), want);
                        (
                            Change::Put {
                                value: v.clone(),
                                expires_at: at,
                            },
                            (),
                        )
                    })
                    .unwrap();
                    set(&mut model);
                }
                3 => {
                    assert_eq!(db.delete(k).unwrap(), model.remove(k).is_some());
                }
                4 => {
                    assert_eq!(db.take(k), model.remove(k).map(|x| x.0));
                }
                5 => {
                    let changed = model.contains_key(k);
                    assert_eq!(db.expire(k, at).unwrap(), changed);
                    if changed {
                        if at == Some(past) {
                            model.remove(k);
                        } else {
                            model.get_mut(k).unwrap().1 = at;
                        }
                    }
                }
                6 => {
                    assert_eq!(db.replace_if_present(k, &v), model.contains_key(k));
                    if let Some(old) = model.get_mut(k) {
                        *old = (v.clone(), None);
                    }
                }
                7 => {
                    let other = &keys[(i + 1) % keys.len()];
                    let wants = [model.get(k), model.get(other)]
                        .map(|v| v.map(|(b, at)| (b.as_slice(), *at)));
                    db.transaction([k.as_slice(), other.as_slice()], |old| {
                        assert_eq!(old.map(|e| e.map(|x| (x.value, x.expires_at))), wants);
                        (
                            [
                                Change::Put {
                                    value: v.clone(),
                                    expires_at: at,
                                },
                                Change::Delete,
                            ],
                            (),
                        )
                    })
                    .unwrap();
                    set(&mut model);
                    model.remove(other);
                }
                _ => {
                    if step % 17 == 0 {
                        db.sweep().unwrap();
                    }
                    if step % 257 == 0 {
                        db.shrink_to_fit();
                    }
                }
            }
            let verify = |k: &Vec<u8>| {
                assert_eq!(db.expiration(k), model.get(k).map(|v| v.1));
                assert_eq!(db.get_owned(k).as_ref(), model.get(k).map(|v| &v.0));
            };
            verify(k);
            if step % 1024 == 0 {
                for k in &keys {
                    verify(k);
                }
            }
        }
    }
}
