use nazo_state_algebra_kernel::{CAPACITY, Full, MODULUS, TunedPage};

fn direct_eval(coefficients: &[u8], x: u64) -> u64 {
    // Independently sum powers rather than use the implementation's Horner loop.
    let mut power = 1;
    let mut result = 0;
    for &coefficient in coefficients {
        result = (result + u64::from(coefficient) * power) % u64::from(MODULUS);
        power = power * x % u64::from(MODULUS);
    }
    result
}

fn representative_label(label: u64, mask: u8) -> bool {
    (1..=CAPACITY as u64).contains(&label) && mask & (1 << (label - 1)) != 0
}

fn check_all_inputs(page: &TunedPage<u64>) {
    let metadata = page.tuned_metadata();
    let m = usize::from(metadata.base.roots);
    let mut false_preimages = 0;
    let mut total_preimages = 0;
    for x in 0..u64::from(MODULUS) {
        let p = direct_eval(&metadata.base.characteristic, x);
        let q = direct_eval(&metadata.base.locator, x);
        let expected = (q + u64::from(metadata.selected_c) * p) % u64::from(MODULUS);
        let actual = u64::from(page.locator_label(x));
        assert_eq!(actual, expected);
        assert_eq!(direct_eval(&metadata.locator, x), expected);
        if representative_label(actual, metadata.base.representative_mask) {
            total_preimages += 1;
            if p != 0 {
                false_preimages += 1;
            }
        }
        assert_eq!(page.get(u64::MAX, x), None);
    }
    assert_eq!(
        false_preimages,
        usize::from(metadata.false_representative_preimages)
    );
    if m != 0 {
        assert!(false_preimages < m);
        assert!(total_preimages < 2 * m);
        assert_eq!(total_preimages, m + false_preimages);
    } else {
        assert_eq!(total_preimages, 0);
    }
    page.check_invariants().unwrap();
}

#[test]
fn all_residues_verify_bound_for_one_through_eight_roots_and_rep_changes() {
    for offset in 0..u64::from(MODULUS) {
        let mut page = TunedPage::new();
        for m in 1..=CAPACITY {
            let hash = (offset + (m as u64 - 1) * 29) % u64::from(MODULUS);
            assert_eq!(page.insert(m as u64, hash, m as u64), Ok(None));
            assert_eq!(usize::from(page.metadata().roots), m);
            check_all_inputs(&page);
        }
        // Give the root at label one a second key, then move its representative
        // into a high-numbered hole. The valid label set is no longer a prefix.
        let last_hash = (offset + 7 * 29) % u64::from(MODULUS);
        assert_eq!(page.remove(8, last_hash), Some(8));
        assert_eq!(page.insert(100, offset + 251, 100), Ok(None));
        assert_eq!(page.remove(1, offset), Some(1));
        assert_eq!(page.metadata().roots, 7);
        assert_eq!(page.metadata().representative_mask, 0b1111_1110);
        check_all_inputs(&page);
        assert_eq!(page.get(100, offset + 251), Some(&100));
    }
}

#[test]
fn selector_is_the_first_global_minimum_by_independent_exhaustion() {
    for m in 1..=CAPACITY {
        let mut page = TunedPage::new();
        for i in 0..m {
            assert_eq!(
                page.insert(i as u64, (i as u64 * 19 + 7) % 251, i as u64),
                Ok(None)
            );
        }
        let metadata = page.tuned_metadata();
        let mut best_c = 0;
        let mut best_false = usize::MAX;
        for c in 0..u64::from(MODULUS) {
            let mut false_preimages = 0;
            for x in 0..u64::from(MODULUS) {
                let p = direct_eval(&metadata.base.characteristic, x);
                if p == 0 {
                    continue;
                }
                let q = direct_eval(&metadata.base.locator, x);
                if representative_label((q + c * p) % 251, metadata.base.representative_mask) {
                    false_preimages += 1;
                }
            }
            if false_preimages < best_false {
                best_c = c;
                best_false = false_preimages;
            }
        }
        assert_eq!(u64::from(metadata.selected_c), best_c);
        assert_eq!(
            usize::from(metadata.false_representative_preimages),
            best_false
        );
    }
}

#[test]
fn nonlinear_locator_requires_a_nonzero_selector() {
    let mut page = TunedPage::new();
    for (slot, root) in [0, 1, 3].into_iter().enumerate() {
        assert_eq!(page.insert(slot as u64, root, slot as u64), Ok(None));
    }
    let metadata = page.tuned_metadata();
    // Independently enumerate the actual Q+cP outputs for all c and x. The
    // non-affine roots prevent the trivial affine permutation seen above.
    let mut counts = [0_usize; MODULUS as usize];
    for (c, count) in counts.iter_mut().enumerate() {
        for x in 0..u64::from(MODULUS) {
            let p = direct_eval(&metadata.base.characteristic, x);
            if p == 0 {
                continue;
            }
            let q = direct_eval(&metadata.base.locator, x);
            if representative_label(
                (q + c as u64 * p) % u64::from(MODULUS),
                metadata.base.representative_mask,
            ) {
                *count += 1;
            }
        }
    }
    let first_minimum = counts
        .iter()
        .position(|&count| count == *counts.iter().min().unwrap())
        .unwrap();
    assert_eq!(counts.iter().sum::<usize>(), 3 * (MODULUS as usize - 3));
    assert!(counts[0] > counts[first_minimum]);
    assert_ne!(first_minimum, 0);
    assert_eq!(usize::from(metadata.selected_c), first_minimum);
    assert_eq!(
        usize::from(metadata.false_representative_preimages),
        counts[first_minimum]
    );
    check_all_inputs(&page);
}

#[test]
fn actual_degree_is_trimmed_for_zero_one_and_two_roots() {
    let mut page = TunedPage::new();
    assert_eq!(page.tuned_metadata().coefficient_count, 0);
    assert_eq!(page.insert(1, 0, 11), Ok(None));
    assert_eq!(page.tuned_metadata().selected_c, 1);
    assert_eq!(page.tuned_metadata().coefficient_count, 2);
    assert_eq!(page.tuned_metadata().false_representative_preimages, 0);
    assert_eq!(page.insert(2, 250, 22), Ok(None));
    // Q is a bijective affine map for two distinct representative labels.
    assert_eq!(page.tuned_metadata().selected_c, 0);
    assert_eq!(page.tuned_metadata().coefficient_count, 2);
    assert_eq!(page.tuned_metadata().false_representative_preimages, 0);
    assert_eq!(page.remove(1, 0), Some(11));
    check_all_inputs(&page);
    assert_eq!(page.remove(2, 250), Some(22));
    check_all_inputs(&page);
    assert_eq!(page.tuned_metadata().coefficient_count, 0);
}

#[test]
fn full_rejection_and_value_overwrite_leave_selector_unchanged() {
    let mut page = TunedPage::new();
    for key in 0..CAPACITY as u64 {
        assert_eq!(page.insert(key, key, key), Ok(None));
    }
    let metadata = page.tuned_metadata();
    let update_stats = page.stats();
    let tuning_stats = page.tuning_stats();
    assert_eq!(
        page.insert(99, 99, 99),
        Err(Full {
            key: 99,
            prehash: 99,
            value: 99
        })
    );
    assert_eq!(page.tuned_metadata(), metadata);
    assert_eq!(page.stats(), update_stats);
    assert_eq!(page.tuning_stats(), tuning_stats);
    assert_eq!(page.insert(4, 4, 400), Ok(Some(4)));
    assert_eq!(page.tuned_metadata(), metadata);
    assert_eq!(page.tuning_stats(), tuning_stats);
    assert_eq!(page.get(4, 4), Some(&400));
}

#[test]
fn native_slots_and_addresses_stay_stable_through_retuning() {
    let mut page = TunedPage::new();
    for key in 0..CAPACITY as u64 {
        assert_eq!(page.insert(key, key, [key; 4]), Ok(None));
    }
    for survivor in 0..CAPACITY as u64 {
        let slot = page.slot_of(survivor, survivor);
        let address = page.get(survivor, survivor).unwrap() as *const [u64; 4] as usize;
        for changed in 0..CAPACITY as u64 {
            if changed == survivor {
                continue;
            }
            assert_eq!(page.remove(changed, changed), Some([changed; 4]));
            assert_eq!(page.insert(changed, changed, [changed; 4]), Ok(None));
        }
        assert_eq!(page.slot_of(survivor, survivor), slot);
        assert_eq!(
            page.get(survivor, survivor).unwrap() as *const [u64; 4] as usize,
            address
        );
    }
}

#[cfg(feature = "diagnostics")]
#[test]
fn diagnostics_count_only_necessary_retuning() {
    let mut page = TunedPage::new();
    assert_eq!(page.insert(10, 0, 1), Ok(None));
    assert_eq!(page.tuning_stats().retunes, 1);
    assert_eq!(page.tuning_stats().nonroot_inversions, 0);
    assert_eq!(page.tuning_stats().histogram_increments, 0);
    assert_eq!(page.insert(11, 251, 2), Ok(None));
    assert_eq!(page.insert(11, 251, 3), Ok(Some(2)));
    assert_eq!(page.remove(11, 251), Some(3));
    assert_eq!(page.tuning_stats().retunes, 1);
    assert_eq!(page.insert(11, 251, 4), Ok(None));
    assert_eq!(page.remove(10, 0), Some(1));
    assert_eq!(page.tuning_stats().retunes, 2);
    assert_eq!(page.remove(11, 251), Some(4));
    assert_eq!(page.tuning_stats().retunes, 3);
    assert_eq!(page.tuning_stats().nonroot_inversions, 0);
    assert_eq!(page.tuning_stats().histogram_increments, 0);
    assert_eq!(page.tuning_stats().metadata_multiplications, 0);

    assert_eq!(page.insert(12, 0, 12), Ok(None));
    assert_eq!(page.insert(13, 1, 13), Ok(None));
    assert_eq!(page.tuning_stats().retunes, 5);
    assert_eq!(page.tuning_stats().nonroot_inversions, 0);
    assert_eq!(page.tuning_stats().histogram_increments, 0);
    assert_eq!(page.tuning_stats().metadata_multiplications, 0);
    assert_eq!(page.insert(14, 3, 14), Ok(None));
    assert_eq!(page.tuning_stats().retunes, 6);
    assert_eq!(page.tuning_stats().nonroot_inversions, 248);
    assert_eq!(page.tuning_stats().histogram_increments, 744);
    assert_eq!(page.tuning_stats().metadata_multiplications, 1997);
    assert_eq!(page.remove(14, 3), Some(14));
    assert_eq!(page.tuning_stats().retunes, 7);
    assert_eq!(page.tuning_stats().nonroot_inversions, 248);
    assert_eq!(page.tuning_stats().histogram_increments, 744);
    assert_eq!(page.tuning_stats().metadata_multiplications, 1997);
}
