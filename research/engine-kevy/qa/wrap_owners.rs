use nazo_state::Store;
use std::collections::BTreeMap;
use std::hash::{BuildHasherDefault, Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering::Relaxed};

struct Ledger {
    next: AtomicUsize,
    seen: AtomicUsize,
    hash_fault: AtomicUsize,
    eq_fault: AtomicUsize,
    drops: [AtomicU8; 768],
}

struct Owner(usize, Arc<Ledger>);
impl Owner {
    fn new(ledger: &Arc<Ledger>) -> Self {
        Self(ledger.next.fetch_add(1, Relaxed), ledger.clone())
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        assert_eq!(self.1.drops[self.0].fetch_add(1, Relaxed), 0);
    }
}

struct Key {
    logical: u64,
    hash: u64,
    owner: Owner,
}
impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        let equal = self.logical == other.logical;
        if equal {
            if self.owner.1.eq_fault.load(Relaxed) == other.owner.0 {
                panic!("probe Eq");
            }
            self.owner.1.seen.store(self.owner.0, Relaxed);
        }
        equal
    }
}
impl Eq for Key {}
impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        if self.owner.1.hash_fault.load(Relaxed) == self.owner.0 {
            panic!("probe Hash");
        }
        state.write_u64(self.hash);
    }
}

#[derive(Default)]
struct ExactHash(u64);
impl Hasher for ExactHash {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        panic!("only the Key's documented hash stream is expected");
    }
    fn write_u64(&mut self, n: u64) {
        self.0 = n;
    }
}
type TestStore = Store<Key, (Owner, Box<u64>), BuildHasherDefault<ExactHash>>;
type Model = BTreeMap<u64, (usize, usize, usize, u64)>;

fn key(ledger: &Arc<Ledger>, logical: u64, all_equal: bool) -> Key {
    let hash = if all_equal {
        127
    } else {
        // Same low seven bits, distinct table tags and reverse shard order.
        (logical << 57) | ((127 - logical) << 32) | 127
    };
    Key {
        logical,
        hash,
        owner: Owner::new(ledger),
    }
}

fn verify(store: &TestStore, model: &Model, ledger: &Arc<Ledger>, all_equal: bool) {
    for logical in 0..80 {
        ledger.seen.store(0, Relaxed);
        let query = key(ledger, logical, all_equal);
        store.read(&query, |actual| match (model.get(&logical), actual) {
            (None, None) => {}
            (Some(&(key_owner, owner, address, raw)), Some((o, payload))) => {
                assert_eq!(ledger.seen.load(Relaxed), key_owner);
                assert_eq!(o.0, owner);
                assert_eq!(&**payload as *const u64 as usize, address);
                assert_eq!(**payload, raw);
            }
            _ => panic!("presence mismatch at {logical}"),
        });
    }
    for owner in 1..ledger.next.load(Relaxed) {
        let live = model.values().any(|&(k, v, _, _)| owner == k || owner == v);
        assert_eq!(
            ledger.drops[owner].load(Relaxed),
            u8::from(!live),
            "owner {owner}"
        );
    }
}

#[test]
fn wraps_at_slot_127_and_preserves_owned_objects() {
    for all_equal in [false, true] {
        let ledger = Arc::new(Ledger {
            next: AtomicUsize::new(1),
            seen: AtomicUsize::new(0),
            hash_fault: AtomicUsize::new(0),
            eq_fault: AtomicUsize::new(0),
            drops: std::array::from_fn(|_| AtomicU8::new(0)),
        });
        let store = TestStore::with_hasher_and_shards(0, 64, Default::default());
        let mut model = Model::new();
        let mut mixed = vec![1, 1, 64, 3, 1, 65, 3, 66];
        mixed.extend((8..63).map(|i| if i % 3 == 0 { i % 8 } else { i + 8 }));
        mixed.push(64);
        for (epoch, ids) in [(0, (0..64).rev().collect::<Vec<u64>>()), (1, mixed)] {
            assert_eq!(ids.len(), 64);
            let mut final_submitted = Model::new();
            let inputs = ids
                .into_iter()
                .enumerate()
                .map(|(i, id)| {
                    let k = key(&ledger, id, all_equal);
                    let v = Owner::new(&ledger);
                    let raw = epoch * 1000 + i as u64;
                    let payload = Box::new(raw);
                    final_submitted
                        .insert(id, (k.owner.0, v.0, &*payload as *const u64 as usize, raw));
                    (k, (v, payload))
                })
                .collect();
            for (id, next) in final_submitted {
                let retained_key = model.get(&id).map_or(next.0, |old| old.0);
                model.insert(id, (retained_key, next.1, next.2, next.3));
            }
            store.replace_many_owned(inputs).unwrap();
            verify(&store, &model, &ledger, all_equal);

            // Width 64 includes both arbitrary repeats and absent keys.
            let ids = (0..64).map(|i| (i / 2) * 2).collect::<Vec<_>>();
            let expected = ids.iter().filter(|id| model.remove(id).is_some()).count();
            let inputs = ids
                .into_iter()
                .map(|id| key(&ledger, id, all_equal))
                .collect();
            assert_eq!(store.remove_many_owned(inputs).unwrap(), expected);
            verify(&store, &model, &ledger, all_equal);
        }
        drop(store);
        let created = ledger.next.load(Relaxed) - 1;
        assert!((1..=created).all(|i| ledger.drops[i].load(Relaxed) == 1));
        println!(
            "start_slot=127 full_hash_collision={all_equal} largest_batch=64 owners={created} all_dropped_once=true"
        );
    }
}

#[test]
fn user_hash_or_equality_unwind_after_prior_swaps_keeps_every_resident() {
    for deleting in [false, true] {
        for in_eq in [false, true] {
            let ledger = Arc::new(Ledger {
                next: AtomicUsize::new(1),
                seen: AtomicUsize::new(0),
                hash_fault: AtomicUsize::new(0),
                eq_fault: AtomicUsize::new(0),
                drops: std::array::from_fn(|_| AtomicU8::new(0)),
            });
            let store = TestStore::with_hasher_and_shards(0, 64, Default::default());
            let old = key(&ledger, 2, true);
            let kept = (Owner::new(&ledger), Box::new(42));
            let mut model = Model::new();
            model.insert(
                2,
                (old.owner.0, kept.0.0, &*kept.1 as *const u64 as usize, 42),
            );
            store.replace_many_owned(vec![(old, kept)]).unwrap();
            let keys = [2, 2, 63, 39, 39, 61, 63]
                .into_iter()
                .map(|id| key(&ledger, id, true))
                .collect::<Vec<_>>();
            let control = if in_eq {
                &ledger.eq_fault
            } else {
                &ledger.hash_fault
            };
            control.store(keys.last().unwrap().owner.0, Relaxed);
            let fault = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                if deleting {
                    store.remove_many_owned(keys).unwrap();
                } else {
                    let puts = keys
                        .into_iter()
                        .map(|key| (key, (Owner::new(&ledger), Box::new(99))))
                        .collect();
                    store.replace_many_owned(puts).unwrap();
                }
            }))
            .unwrap_err();
            control.store(0, Relaxed);
            assert_eq!(
                fault.downcast_ref::<&str>(),
                Some(&if in_eq { "probe Eq" } else { "probe Hash" })
            );
            verify(&store, &model, &ledger, true);
            drop(store);
            assert!((1..ledger.next.load(Relaxed)).all(|i| ledger.drops[i].load(Relaxed) == 1));
            println!(
                "wide_before_lock deleting={deleting} eq_fault={in_eq} residents_intact=true all_dropped_once=true"
            );
        }
    }
}
