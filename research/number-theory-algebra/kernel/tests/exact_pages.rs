use nazo_state_algebra_kernel::{
    AlgebraPage, CAPACITY, Full, GuardedAlgebraPage, HashbrownPage, MODULUS, Page, ResidueSwarPage,
    ScalarPage, SwarPage, TunedPage, swar_zero_candidates,
};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

fn next(rng: &mut u64) -> u64 {
    *rng = rng.wrapping_add(0x9e37_79b9_7f4a_7c15);
    mix(*rng)
}

fn supplied_hash(key: u64, mode: u64, seed: u64) -> u64 {
    match mode {
        0 => mix(key ^ seed),
        1 => (mix(key ^ seed) & ((1_u64 << 55) - 1)) * u64::from(MODULUS),
        2 => u64::MAX,
        _ => (mix(key ^ seed) & ((1_u64 << 55) - 1)) * u64::from(MODULUS) + key % 3,
    }
}

fn randomized_histories<P: Page<u64>>() {
    for mode in 0..4 {
        for seed in 1..=16 {
            let mut page = P::default();
            let mut reference = BTreeMap::<u64, u64>::new();
            let mut rng = seed;
            for step in 0..2048_u64 {
                let key = next(&mut rng) % 32;
                let hash = supplied_hash(key, mode, seed);
                match next(&mut rng) % 10 {
                    0..=4 => {
                        let expected = if reference.len() < CAPACITY || reference.contains_key(&key)
                        {
                            Ok(reference.insert(key, step))
                        } else {
                            Err(Full {
                                key,
                                prehash: hash,
                                value: step,
                            })
                        };
                        assert_eq!(page.insert(key, hash, step), expected);
                    }
                    5..=7 => assert_eq!(page.remove(key, hash), reference.remove(&key)),
                    _ => assert_eq!(page.get(key, hash), reference.get(&key)),
                }
                assert_eq!(page.len(), reference.len());
                assert_eq!(page.is_empty(), reference.is_empty());
                if step % 31 == 0 {
                    page.check_invariants().unwrap();
                    for key in 0..32 {
                        assert_eq!(
                            page.get(key, supplied_hash(key, mode, seed)),
                            reference.get(&key)
                        );
                    }
                }
            }
            page.check_invariants().unwrap();
        }
    }
}

#[test]
fn algebra_randomized_against_btree_map() {
    randomized_histories::<AlgebraPage<u64>>();
}
#[test]
fn guarded_algebra_randomized_against_btree_map() {
    randomized_histories::<GuardedAlgebraPage<u64>>();
}
#[test]
fn tuned_randomized_against_btree_map() {
    randomized_histories::<TunedPage<u64>>();
}
#[test]
fn scalar_randomized_against_btree_map() {
    randomized_histories::<ScalarPage<u64>>();
}
#[test]
fn swar_randomized_against_btree_map() {
    randomized_histories::<SwarPage<u64>>();
}
#[test]
fn residue_swar_randomized_against_btree_map() {
    randomized_histories::<ResidueSwarPage<u64>>();
}
#[test]
fn hashbrown_randomized_against_btree_map() {
    randomized_histories::<HashbrownPage<u64>>();
}

#[test]
fn every_field_residue_and_every_deletion_position() {
    for start in 0..u64::from(MODULUS) {
        for deleted in 0..CAPACITY {
            let mut page = AlgebraPage::new();
            let hashes: [u64; CAPACITY] = std::array::from_fn(|i| (start + i as u64 * 31) % 251);
            for (slot, &hash) in hashes.iter().enumerate() {
                assert_eq!(page.insert(slot as u64 + 1, hash, slot), Ok(None));
            }
            page.check_invariants().unwrap();
            assert_eq!(
                page.remove(deleted as u64 + 1, hashes[deleted]),
                Some(deleted)
            );
            page.check_invariants().unwrap();
            for (slot, &hash) in hashes.iter().enumerate() {
                assert_eq!(
                    page.get(slot as u64 + 1, hash).copied(),
                    (slot != deleted).then_some(slot)
                );
                if slot != deleted {
                    assert_eq!(page.slot_of(slot as u64 + 1, hash), Some(slot));
                }
            }
            assert_eq!(page.insert(100, hashes[deleted], 100), Ok(None));
            assert_eq!(page.slot_of(100, hashes[deleted]), Some(deleted));
            page.check_invariants().unwrap();
        }
    }
}

#[test]
fn one_root_locator_is_constant_at_every_residue() {
    for root in 0..u64::from(MODULUS) {
        let mut page = AlgebraPage::new();
        assert_eq!(page.insert(123, root, 456), Ok(None));
        let mut histogram = [0; MODULUS as usize];
        for input in 0..u64::from(MODULUS) {
            histogram[usize::from(page.locator_label(input))] += 1;
            // Distinct full key makes every probe an exact negative query.
            assert_eq!(page.get(u64::MAX, input), None);
        }
        assert_eq!(histogram[1], usize::from(MODULUS));
        assert_eq!(page.get(123, root), Some(&456));
        assert_eq!(page.remove(123, root), Some(456));
        assert!(page.is_empty());
        assert_eq!(page.locator_label(root), 0);
        assert_eq!(page.metadata().characteristic[0], 1);
        page.check_invariants().unwrap();
    }
}

fn collisions<P: Page<u64>>(full_hash_collision: bool) {
    for root in [0, 1, 250] {
        let mut page = P::default();
        let hash = |key: u64| {
            if full_hash_collision {
                u64::MAX
            } else {
                root + key * 251
            }
        };
        for key in 0..CAPACITY as u64 {
            assert_eq!(page.insert(key, hash(key), key + 10), Ok(None));
        }
        assert_eq!(
            page.insert(100, hash(100), 999),
            Err(Full {
                key: 100,
                prehash: hash(100),
                value: 999
            })
        );
        assert_eq!(page.insert(7, hash(7), 700), Ok(Some(17)));
        page.check_invariants().unwrap();
        // Delete a nonrepresentative, reuse its hole, then delete representatives.
        assert_eq!(page.remove(3, hash(3)), Some(13));
        assert_eq!(page.insert(30, hash(30), 300), Ok(None));
        for key in [0, 1, 2, 4, 5, 6, 7, 30] {
            assert_eq!(page.get(100, hash(100)), None);
            assert_eq!(
                page.remove(key, hash(key)),
                Some(match key {
                    7 => 700,
                    30 => 300,
                    _ => key + 10,
                })
            );
            page.check_invariants().unwrap();
        }
        assert!(page.is_empty());
    }
}

#[test]
fn residue_and_full_hash_collisions_have_exact_fallback() {
    for full_hash in [false, true] {
        collisions::<AlgebraPage<u64>>(full_hash);
        collisions::<TunedPage<u64>>(full_hash);
        collisions::<ScalarPage<u64>>(full_hash);
        collisions::<SwarPage<u64>>(full_hash);
        collisions::<HashbrownPage<u64>>(full_hash);
    }
}

#[test]
fn representative_changes_with_other_roots_preserve_every_label() {
    let keys = [10, 11, 20, 21, 30, 31, 40, 41];
    let hashes = [0, 251, 1, 252, 249, 500, 250, 501];
    for first in [0, 2, 4, 6] {
        let mut page = AlgebraPage::new();
        for i in 0..CAPACITY {
            assert_eq!(page.insert(keys[i], hashes[i], i), Ok(None));
        }
        let before = page.metadata();
        assert_eq!(before.roots, 4);
        assert_eq!(before.representative_mask, 0b0101_0101);
        assert_eq!(before.collision_mask, before.representative_mask);
        assert_eq!(page.remove(keys[first], hashes[first]), Some(first));
        page.check_invariants().unwrap();
        assert_eq!(page.metadata().characteristic, before.characteristic);
        for i in 0..CAPACITY {
            if i != first {
                assert_eq!(page.get(keys[i], hashes[i]), Some(&i));
            }
        }
        // Reusing a lower-numbered hole does not move or change the successor.
        let successor = first + 1;
        assert_eq!(page.insert(1000, hashes[first] + 2510, 99), Ok(None));
        assert_eq!(page.locator_label(hashes[first]), (successor + 1) as u8);
        assert_eq!(page.slot_of(1000, hashes[first] + 2510), Some(first));
        page.check_invariants().unwrap();
        assert_eq!(page.remove(1000, hashes[first] + 2510), Some(99));
        assert_eq!(page.metadata().collision_mask & (1 << successor), 0);
        page.check_invariants().unwrap();
    }
}

#[test]
fn full_capacity_rejection_keeps_all_algebra_metadata_unchanged() {
    let mut page = AlgebraPage::new();
    for key in 0..CAPACITY as u64 {
        assert_eq!(page.insert(key, key, key), Ok(None));
    }
    let metadata = page.metadata();
    let stats = page.stats();
    assert_eq!(
        page.insert(999, 999, 999),
        Err(Full {
            key: 999,
            prehash: 999,
            value: 999
        })
    );
    assert_eq!(page.metadata(), metadata);
    assert_eq!(page.stats(), stats);
    for key in 0..CAPACITY as u64 {
        assert_eq!(page.get(key, key), Some(&key));
    }
}

#[test]
fn fixed_pages_preserve_native_payload_address_on_unrelated_changes() {
    let mut algebra = AlgebraPage::new();
    let mut scalar = ScalarPage::new();
    let mut swar = SwarPage::new();
    for key in 0..CAPACITY as u64 {
        let hash = supplied_hash(key, 3, 1);
        assert_eq!(algebra.insert(key, hash, [key; 4]), Ok(None));
        assert_eq!(scalar.insert(key, hash, [key; 4]), Ok(None));
        assert_eq!(swar.insert(key, hash, [key; 4]), Ok(None));
    }
    for survivor in 0..CAPACITY as u64 {
        let hash = supplied_hash(survivor, 3, 1);
        let slot = algebra.slot_of(survivor, hash);
        let addresses = [
            algebra.get(survivor, hash).unwrap() as *const [u64; 4] as usize,
            scalar.get(survivor, hash).unwrap() as *const [u64; 4] as usize,
            swar.get(survivor, hash).unwrap() as *const [u64; 4] as usize,
        ];
        for deleted in 0..CAPACITY as u64 {
            if deleted == survivor {
                continue;
            }
            let deleted_hash = supplied_hash(deleted, 3, 1);
            assert_eq!(algebra.remove(deleted, deleted_hash), Some([deleted; 4]));
            assert_eq!(scalar.remove(deleted, deleted_hash), Some([deleted; 4]));
            assert_eq!(swar.remove(deleted, deleted_hash), Some([deleted; 4]));
            assert_eq!(
                algebra.insert(deleted, deleted_hash, [deleted; 4]),
                Ok(None)
            );
            assert_eq!(scalar.insert(deleted, deleted_hash, [deleted; 4]), Ok(None));
            assert_eq!(swar.insert(deleted, deleted_hash, [deleted; 4]), Ok(None));
        }
        assert_eq!(algebra.slot_of(survivor, hash), slot);
        assert_eq!(scalar.slot_of(survivor, hash), slot);
        assert_eq!(swar.slot_of(survivor, hash), slot);
        assert_eq!(
            addresses,
            [
                algebra.get(survivor, hash).unwrap() as *const [u64; 4] as usize,
                scalar.get(survivor, hash).unwrap() as *const [u64; 4] as usize,
                swar.get(survivor, hash).unwrap() as *const [u64; 4] as usize,
            ]
        );
    }
}

#[derive(Debug)]
struct Tracked {
    id: usize,
    drops: Rc<Vec<Cell<usize>>>,
}

impl Drop for Tracked {
    fn drop(&mut self) {
        self.drops[self.id].set(self.drops[self.id].get() + 1);
    }
}

fn native_non_clone<P: Page<Tracked>>() {
    let drops = Rc::new((0..11).map(|_| Cell::new(0)).collect::<Vec<_>>());
    let make = |id| Tracked {
        id,
        drops: Rc::clone(&drops),
    };
    {
        let mut page = P::default();
        for id in 0..CAPACITY {
            assert!(page.insert(id as u64, 0, make(id)).unwrap().is_none());
        }
        let old = page.insert(0, 0, make(8)).unwrap().unwrap();
        assert_eq!(old.id, 0);
        assert_eq!(drops[0].get(), 0);
        drop(old);
        assert_eq!(drops[0].get(), 1);
        let rejected = page.insert(99, 0, make(9)).unwrap_err();
        assert_eq!(rejected.value.id, 9);
        assert_eq!(drops[9].get(), 0);
        drop(rejected);
        assert_eq!(drops[9].get(), 1);
        let removed = page.remove(1, 0).unwrap();
        assert_eq!(removed.id, 1);
        assert_eq!(drops[1].get(), 0);
        drop(removed);
        assert_eq!(drops[1].get(), 1);
        assert!(page.insert(10, 0, make(10)).unwrap().is_none());
        page.check_invariants().unwrap();
    }
    for (id, count) in drops.iter().enumerate() {
        assert_eq!(count.get(), 1, "drop count for {id}");
    }
}

#[test]
fn native_nonclone_values_drop_exactly_once() {
    native_non_clone::<AlgebraPage<Tracked>>();
    native_non_clone::<TunedPage<Tracked>>();
    native_non_clone::<ScalarPage<Tracked>>();
    native_non_clone::<SwarPage<Tracked>>();
    native_non_clone::<HashbrownPage<Tracked>>();
}

#[test]
fn swar_has_no_false_negatives_in_exhaustive_adjacent_byte_patterns() {
    for position in 0..7 {
        for pattern in 0..=u16::MAX {
            let shift = position * 8;
            let word =
                (0x8080_8080_8080_8080 & !(0xffff_u64 << shift)) | (u64::from(pattern) << shift);
            let candidates = swar_zero_candidates(word);
            for slot in 0..CAPACITY {
                if (word >> (slot * 8)) as u8 == 0 {
                    assert_ne!(candidates & (0x80_u64 << (slot * 8)), 0);
                }
            }
        }
    }
    // The extra lane is intentional; the exact-key comparison must reject it.
    assert_eq!(swar_zero_candidates(0x8080_8080_8080_0100) & 0xffff, 0x8080);
}

#[test]
fn every_eight_bit_tag_with_borrows_and_holes() {
    for tag in 0..=u8::MAX {
        let mut page = SwarPage::new();
        for key in 0..CAPACITY as u64 {
            let hash = u64::from(tag.wrapping_add(key as u8)) << 56;
            assert_eq!(page.insert(key, hash, key), Ok(None));
        }
        for key in 0..CAPACITY as u64 {
            let hash = u64::from(tag.wrapping_add(key as u8)) << 56;
            assert_eq!(page.get(key, hash), Some(&key));
            assert_eq!(page.get(key + 100, hash), None);
            assert_eq!(page.remove(key, hash), Some(key));
            assert_eq!(page.get(key, hash), None);
        }
        page.check_invariants().unwrap();
    }
}

#[test]
fn metadata_distributions_are_exactly_enumerable_without_payload_access() {
    for roots in 0..=CAPACITY {
        let mut page = AlgebraPage::new();
        for key in 0..roots as u64 {
            assert_eq!(page.insert(key, mix(key), ()), Ok(None));
        }
        let mut labels = [0_u16; MODULUS as usize];
        for r in 0..u64::from(MODULUS) {
            labels[usize::from(page.locator_label(r))] += 1;
        }
        assert_eq!(
            labels.iter().map(|&n| u32::from(n)).sum::<u32>(),
            u32::from(MODULUS)
        );
        page.check_invariants().unwrap();
    }
}
