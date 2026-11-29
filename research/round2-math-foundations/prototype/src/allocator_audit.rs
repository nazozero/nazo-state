//! Tiny mathematical audit; no allocator implementation or timing experiment.
//! Rust 1.100.0, Edition 2024, standard library only, no unsafe.

fn take_one(items: &[u8], remaining: &mut u16, size: u8) -> u16 {
    let i = items.iter().enumerate()
        .find(|(i, value)| **value == size && *remaining & (1u16 << i) != 0)
        .map(|(i, _)| i).expect("construction requested an unavailable item");
    let bit = 1u16 << i;
    *remaining ^= bit;
    bit
}

fn construct(items: &[u8], counts: [u8; 4]) -> Vec<u16> {
    let n = items.len();
    if n <= 6 {
        return (0..n).step_by(3).map(|start| {
            (start..(start + 3).min(n)).fold(0, |mask, i| mask | (1u16 << i))
        }).collect();
    }
    let mut remaining = (1u16 << n) - 1;
    let mut left = 0u16;
    let mut right = 0u16;
    let need = if n == 7 { 2 } else { 3 };
    let duplicated: u8 = counts.iter().map(|c| c / 2).sum();
    if duplicated >= need {
        let mut left_to_take = need;
        for (s, &count) in counts.iter().enumerate() {
            for _ in 0..(count / 2).min(left_to_take) {
                left |= take_one(items, &mut remaining, s as u8 + 8);
                right |= take_one(items, &mut remaining, s as u8 + 8);
                left_to_take -= 1;
            }
        }
        assert_eq!(left_to_take, 0);
    } else {
        assert_eq!(n, 8);
        assert!(counts.iter().all(|c| c % 2 == 1));
        let a = counts.iter().position(|&c| c >= 3).unwrap() as u8 + 8;
        left |= take_one(items, &mut remaining, 8);
        left |= take_one(items, &mut remaining, 11);
        right |= take_one(items, &mut remaining, 9);
        right |= take_one(items, &mut remaining, 10);
        left |= take_one(items, &mut remaining, a);
        right |= take_one(items, &mut remaining, a);
    }
    vec![left, right, remaining]
}

fn weight(items: &[u8], mask: u16) -> u8 {
    items.iter().enumerate().filter(|(i, _)| mask & (1u16 << i) != 0)
        .map(|(_, value)| *value).sum()
}

fn verify(items: &[u8], bundles: &[u16]) -> u32 {
    let mut used = 0u16;
    let mut totals = 0u64;
    for &bundle in bundles {
        assert_ne!(bundle, 0);
        assert!(bundle.count_ones() <= 3);
        assert_eq!(used & bundle, 0);
        assert!(bundle < (1u16 << items.len()));
        used |= bundle;
        totals |= 1u64 << weight(items, bundle);
    }
    assert_eq!(used, (1u16 << items.len()) - 1);
    assert!(totals.count_ones() <= 2);
    totals.count_ones()
}

#[derive(Default)]
struct Exhaustive { partitions: u64, best_types: u32, best_two_type_reserve: u16 }

fn reserve_weight(mut totals: u64) -> u16 {
    let mut sum = 0;
    while totals != 0 {
        sum += totals.trailing_zeros() as u16;
        totals &= totals - 1;
    }
    sum
}

// Independent exhaustive oracle: fix the lowest uncovered label and enumerate
// all blocks containing it, then recurse. Each set partition occurs exactly once.
fn enumerate(items: &[u8], remaining: u16, max_card: u32, totals: u64,
             result: &mut Exhaustive) {
    if remaining == 0 {
        result.partitions += 1;
        result.best_types = result.best_types.min(totals.count_ones());
        if totals.count_ones() <= 2 {
            result.best_two_type_reserve = result.best_two_type_reserve.min(reserve_weight(totals));
        }
        return;
    }
    let first = 1u16 << remaining.trailing_zeros();
    let tail = remaining ^ first;
    let mut sub = tail;
    loop {
        if sub.count_ones() < max_card {
            let bundle = first | sub;
            let next_totals = totals | (1u64 << weight(items, bundle));
            enumerate(items, remaining ^ bundle, max_card, next_totals, result);
        }
        if sub == 0 { break; }
        sub = (sub - 1) & tail;
    }
}

fn main() {
    let mut cases = 0u32;
    let mut by_population = [0u32; 9];
    let mut checked_partitions = 0u64;
    let mut reserve_comparison = [0u32; 3];
    let mut all_four_comparison = [0u32; 3];
    println!("c8,c9,c10,c11,n,construct_types,minimum_types_card3,partitions_card3,minimum_two_type_reserve,raw_size_class_reserve,bundle_masks_hex");
    for c8 in 0..=8u8 {
        for c9 in 0..=8 - c8 {
            for c10 in 0..=8 - c8 - c9 {
                for c11 in 0..=8 - c8 - c9 - c10 {
                    let counts = [c8, c9, c10, c11];
                    let items: Vec<u8> = counts.iter().enumerate()
                        .flat_map(|(s, &count)| std::iter::repeat_n(s as u8 + 8, count as usize))
                        .collect();
                    let bundles = construct(&items, counts);
                    let construct_types = verify(&items, &bundles);
                    let mut exact = Exhaustive { best_types: u32::MAX,
                        best_two_type_reserve: u16::MAX, ..Default::default() };
                    enumerate(&items, (1u16 << items.len()) - 1, 3, 0, &mut exact);
                    assert!(exact.best_types <= 2);
                    assert!(exact.best_types <= construct_types);
                    let raw_reserve: u16 = counts.iter().enumerate()
                        .filter(|(_, count)| **count > 0).map(|(s, _)| s as u16 + 8).sum();
                    let comparison = match exact.best_two_type_reserve.cmp(&raw_reserve) {
                        std::cmp::Ordering::Less => 0,
                        std::cmp::Ordering::Equal => 1,
                        std::cmp::Ordering::Greater => 2,
                    };
                    reserve_comparison[comparison] += 1;
                    if counts.iter().all(|&c| c > 0) { all_four_comparison[comparison] += 1; }
                    let masks = bundles.iter().map(|m| format!("{m:02x}"))
                        .collect::<Vec<_>>().join("|");
                    println!("{c8},{c9},{c10},{c11},{},{construct_types},{},{},{},{raw_reserve},{masks}",
                             items.len(), exact.best_types, exact.partitions, exact.best_two_type_reserve);
                    cases += 1;
                    by_population[items.len()] += 1;
                    checked_partitions += exact.partitions;
                }
            }
        }
    }
    assert_eq!(cases, 495);
    let bad = [8, 8, 8, 8, 8, 10, 10, 11];
    let mut pair_only = Exhaustive { best_types: u32::MAX,
        best_two_type_reserve: u16::MAX, ..Default::default() };
    enumerate(&bad, 255, 2, 0, &mut pair_only);
    assert_eq!(pair_only.best_types, 3);
    eprintln!("profiles_checked={cases}");
    eprintln!("profiles_by_population={by_population:?}");
    eprintln!("independent_cardinality3_partitions_checked={checked_partitions}");
    eprintln!("minimum_two_type_reserve_vs_raw_classes_less_equal_greater={reserve_comparison:?}");
    eprintln!("same_comparison_all_four_classes_present={all_four_comparison:?}");
    eprintln!("pair_only_counterexample={bad:?}");
    eprintln!("pair_only_partitions_checked={}", pair_only.partitions);
    eprintln!("pair_only_minimum_types={}", pair_only.best_types);
    eprintln!("unsafe_used=false; external_crates=0; benchmark=false; result=PASS");
}
