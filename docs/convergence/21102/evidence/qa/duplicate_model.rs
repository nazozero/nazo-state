// Exhaustive short batches of fully colliding keys, against a position-ordered model.
use nazo_state::Store;
use std::hash::{Hash, Hasher};

#[derive(Eq, PartialEq)]
struct Key(usize);
impl Hash for Key {
    fn hash<H: Hasher>(&self, h: &mut H) {
        0u8.hash(h);
    }
}

const KEYS: usize = 3;
// A fourth colliding key is never submitted, guarding against unrelated mutation.
type Model = [Option<u32>; KEYS + 1];

fn seeded(mask: usize) -> (Store<Key, u32>, Model) {
    let db = Store::with_shards(0, 4);
    let mut model = [None; KEYS + 1];
    for (k, slot) in model.iter_mut().enumerate() {
        if k == KEYS || mask & (1 << k) != 0 {
            let v = 100 + k as u32;
            *slot = Some(v);
            db.insert(Key(k), v);
        }
    }
    (db, model)
}

fn matches(db: &Store<Key, u32>, model: &Model) {
    for (k, expected) in model.iter().enumerate() {
        assert_eq!(db.read(&Key(k), |v| v.copied()), *expected);
    }
    assert_eq!(db.resident_len(), model.iter().flatten().count());
}

fn check_remove(db: &Store<Key, u32>, model: &mut Model, seq: &[usize]) {
    let mut removed = 0;
    for &k in seq {
        if model[k].take().is_some() {
            removed += 1;
        }
    }
    assert_eq!(
        db.remove_many_owned(seq.iter().copied().map(Key).collect())
            .unwrap(),
        removed
    );
    matches(db, model);
}

fn main() {
    let mut cases = 0;
    for n in 0..=5 {
        let sequences = KEYS.pow(n as u32);
        for encoded in 0..sequences {
            let mut number = encoded;
            let seq: Vec<_> = (0..n)
                .map(|_| {
                    let k = number % KEYS;
                    number /= KEYS;
                    k
                })
                .collect();
            for mask in 0..1 << KEYS {
                let (db, mut model) = seeded(mask);
                let entries = seq
                    .iter()
                    .enumerate()
                    .map(|(pos, &k)| {
                        let val = 1000 + pos as u32;
                        model[k] = Some(val);
                        (Key(k), val)
                    })
                    .collect();
                db.replace_many_owned(entries).unwrap();
                matches(&db, &model);
                check_remove(&db, &mut model, &seq);
                let (db, mut original) = seeded(mask);
                check_remove(&db, &mut original, &seq);
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 2912);
    println!(
        "{{\"universe\":3,\"length_from\":0,\"length_through\":5,\"sequences\":364,\"initial_masks\":8,\"cases\":{cases},\"replace_calls\":{cases},\"delete_calls\":{},\"same_full_hash\":true,\"untouched_sentinel\":true}}",
        2 * cases
    );
}
