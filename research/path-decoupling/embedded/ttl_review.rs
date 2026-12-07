use nazo_state::ByteStore;
use std::time::{Duration, Instant};

type Model = Option<(Vec<u8>, Option<Instant>)>;

fn random(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn key(i: usize) -> Vec<u8> {
    let mut key = i.to_le_bytes().to_vec();
    if i % 5 == 0 {
        key.resize(31, 7);
    }
    key
}

fn verify(db: &ByteStore, model: &[Model]) {
    assert_eq!(db.resident_len(), model.iter().flatten().count());
    for (i, row) in model.iter().enumerate() {
        let k = key(i);
        assert_eq!(db.get_owned(&k).as_ref(), row.as_ref().map(|(v, _)| v));
        assert_eq!(db.expiration(&k), row.as_ref().map(|(_, t)| *t));
    }
}

fn main() {
    let zero = Instant::now();
    let due = zero - Duration::from_secs(2);
    let future = zero + Duration::from_secs(3600);
    let mut checked = 0;
    for shards in [1, 16] {
        let mut seed = 101;
        let db = ByteStore::new(shards);
        let mut model = vec![None; 2048];
        for (i, cell) in model.iter_mut().enumerate() {
            let k = key(i);
            let val = vec![i as u8; if i % 9 == 0 { 80 } else { 1 }];
            let at = (i % 4 != 0).then_some(future);
            db.put(&k, &val, at).unwrap();
            *cell = Some((val, at));
        }
        for i in 0..1970 {
            let k = key(i);
            assert!(db.expire(&k, None).unwrap());
            model[i].as_mut().unwrap().1 = None;
        }
        db.put(b"wake", b"x", Some(due)).unwrap();
        db.sweep_budget(shards);
        verify(&db, &model);
        for n in 0..80000 {
            let word = random(&mut seed);
            let i = (word as usize >> 10) % model.len();
            let k = key(i);
            let at = [
                None,
                Some(due),
                Some(future),
                Some(future + Duration::from_millis(i as u64)),
            ][(word >> 50) as usize % 4];
            match word % 5 {
                0 => {
                    assert_eq!(db.delete(&k).unwrap(), model[i].take().is_some());
                }
                1 => {
                    assert_eq!(db.expire(&k, at).unwrap(), model[i].is_some());
                    if let Some(cell) = &mut model[i] {
                        cell.1 = at;
                        if at == Some(due) {
                            model[i] = None;
                        }
                    }
                }
                2 => {
                    assert_eq!(db.take(&k), model[i].take().map(|(v, _)| v));
                }
                _ => {
                    let value = vec![word as u8; [1, 17, 80, 1024][(word >> 42) as usize % 4]];
                    db.put(&k, &value, at).unwrap();
                    model[i] = (at != Some(due)).then_some((value, at));
                }
            }
            if n % 512 == 511 {
                db.sweep_budget(shards);
                verify(&db, &model);
                checked += model.len();
            }
        }
    }
    println!(
        "160000 mutations, {checked} final and intermediate key/deadline checks after regular sweeps, 1/16 shards"
    );
}
