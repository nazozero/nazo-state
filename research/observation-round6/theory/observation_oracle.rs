//! Independent finite checks for ROBUST_OBSERVATIONS.md and ADDRESS_OBSERVATION.md.
//! No timing loop and no main-map implementation dependency.
use std::collections::BTreeSet;

fn assignments(world: &[u8; 3], caps: &[usize; 3]) -> u32 {
    let mut result = 0;
    for code in 0..27 {
        let mut value = code;
        let mut count = [0; 3];
        let mut good = true;
        for mask in world {
            let region = value % 3;
            value /= 3;
            count[region] += 1;
            good &= mask & (1 << region) != 0;
        }
        if good && (0..3).all(|j| count[j] <= caps[j]) {
            result |= 1 << code;
        }
    }
    result
}

fn recursive_matching(masks: &[u8; 3], mut caps: [usize; 3], owner: usize) -> bool {
    if owner == 3 {
        return true;
    }
    for r in 0..3 {
        if masks[owner] & (1 << r) != 0 && caps[r] != 0 {
            caps[r] -= 1;
            if recursive_matching(masks, caps, owner + 1) {
                return true;
            }
            caps[r] += 1;
        }
    }
    false
}

fn hall(masks: &[u8; 3], caps: &[usize; 3]) -> bool {
    for set in 1_u8..8 {
        let mut neighbors = 0_u8;
        for (u, mask) in masks.iter().enumerate() {
            if set & (1 << u) != 0 {
                neighbors |= mask;
            }
        }
        let capacity: usize = (0..3)
            .filter(|r| neighbors & (1 << r) != 0)
            .map(|r| caps[r])
            .sum();
        if set.count_ones() as usize > capacity {
            return false;
        }
    }
    true
}

fn robust_checks() -> (usize, usize, usize) {
    let worlds: Vec<[u8; 3]> = (1..8)
        .flat_map(|a| (1..8).flat_map(move |b| (1..8).map(move |c| [a, b, c])))
        .collect();
    let mut pairs = 0;
    let mut feasible_worlds_no_common = 0;
    for caps in [[1, 1, 1], [2, 1, 1], [1, 2, 2]] {
        let all: Vec<u32> = worlds.iter().map(|w| assignments(w, &caps)).collect();
        for (i, a) in worlds.iter().enumerate() {
            for (j, b) in worlds.iter().enumerate() {
                let robust = std::array::from_fn(|u| a[u] & b[u]);
                let common = all[i] & all[j] != 0;
                assert_eq!(common, recursive_matching(&robust, caps, 0));
                assert_eq!(common, hall(&robust, &caps));
                feasible_worlds_no_common +=
                    usize::from(all[i] != 0 && all[j] != 0 && !common);
                pairs += 1;
            }
        }
    }
    let mut higher_order = 0;
    for r in 2_u32..=10 {
        let full = (1_u32 << r) - 1;
        for world_subset in 1..=full {
            let mut common = full;
            for state in 0..r {
                if world_subset & (1 << state) != 0 {
                    common &= full ^ (1 << state);
                }
            }
            assert_eq!(common != 0, world_subset != full);
            assert_eq!(common, full ^ world_subset);
            higher_order += 1;
        }
    }
    (pairs, feasible_worlds_no_common, higher_order)
}

// One solver selects witness columns; the other partitions state rows into
// groups with a common witness. They do not share the search recurrence.
fn min_witness_cover(worlds: &[u8], witnesses: usize) -> usize {
    (1_u8..(1 << witnesses))
        .filter(|chosen| worlds.iter().all(|allowed| chosen & allowed != 0))
        .map(|chosen| chosen.count_ones() as usize)
        .min()
        .unwrap()
}

fn min_observation_partition(worlds: &[u8], witnesses: usize) -> usize {
    let n = 1 << worlds.len();
    let mut one_message = vec![false; n];
    for (states, feasible) in one_message.iter_mut().enumerate().skip(1) {
        let mut common = (1 << witnesses) - 1;
        for (s, allowed) in worlds.iter().enumerate() {
            if states & (1 << s) != 0 {
                common &= allowed;
            }
        }
        *feasible = common != 0;
    }
    let mut dp = vec![usize::MAX / 2; n];
    dp[0] = 0;
    for states in 1..n {
        let mut group = states;
        while group != 0 {
            if one_message[group] {
                dp[states] = dp[states].min(1 + dp[states ^ group]);
            }
            group = (group - 1) & states;
        }
    }
    dp[n - 1]
}

fn observation_budget_checks() -> (usize, usize) {
    let mut families = 0;
    for witnesses in 1..=4 {
        let choices = (1_usize << witnesses) - 1;
        for state_count in 1..=4 {
            for mut code in 0..choices.pow(state_count as u32) {
                let mut worlds = Vec::new();
                for _ in 0..state_count {
                    worlds.push((code % choices + 1) as u8);
                    code /= choices;
                }
                assert_eq!(
                    min_witness_cover(&worlds, witnesses),
                    min_observation_partition(&worlds, witnesses)
                );
                families += 1;
            }
        }
    }
    let mut supports = 0;
    for routes in 1_u32..=8 {
        let total = 1_usize << routes;
        for budget in 1..=routes {
            let permitted: Vec<usize> = (1..total)
                .filter(|set| set.count_ones() <= budget)
                .collect();
            let mut dp = vec![usize::MAX / 2; total];
            dp[0] = 0;
            for seen in 0..total {
                for support in &permitted {
                    let new = seen | support;
                    if new != seen {
                        dp[new] = dp[new].min(dp[seen] + 1);
                    }
                }
            }
            assert_eq!(dp[total - 1], routes.div_ceil(budget) as usize);
            supports += 1;
        }
    }
    (families, supports)
}

fn next(random: &mut u64) -> u64 {
    *random = random.wrapping_add(0x9e3779b97f4a7c15);
    let mut value = *random;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn address_checks() -> (usize, usize) {
    let mut addresses = 0;
    for log_stride in 0..=12 {
        let stride = 1_u64 << log_stride;
        for base_multiple in [0, 1, 19, 257, 65537] {
            let base = base_multiple * 16 * stride;
            for slot in 0..512 {
                let pointer = base + slot * stride;
                assert_eq!((pointer >> log_stride) & 15, slot % 16);
                addresses += 1;
            }
        }
    }
    let mut random = 0x92ab167e95ca457b;
    let mut route_checks = 0;
    for origin in 0..=45 {
        for _ in 0..1_000 {
            let hash = next(&mut random);
            let color = (hash >> origin) & 15;
            let stride = 64;
            let base = 0x100000;
            let pointer = base + color * stride;
            for age in 0..4 {
                let observed = ((pointer >> 6) >> age) & 1;
                assert_eq!(observed, (hash >> (origin + age)) & 1);
                route_checks += 1;
            }
        }
    }
    // Same color, different out-of-window child; no address-only extension.
    for color in 0..16_u64 {
        let origin = 10;
        let a = color << origin;
        let b = a ^ (1 << (origin + 4));
        assert_eq!((a >> origin) & 15, (b >> origin) & 15);
        assert_ne!((a >> (origin + 4)) & 1, (b >> (origin + 4)) & 1);
    }
    (addresses, route_checks)
}

fn allocator_history_checks() -> (usize, usize) {
    let mut random = 0xfa7744ac9856103d;
    let mut steps = 0;
    let mut skew_examples = 0;
    for mode in 0..3 {
        let mut slots: Vec<bool> = Vec::new();
        let mut live: Vec<usize> = Vec::new();
        let mut counts = [0_usize; 16];
        let mut historical_required = 0;
        for step in 0..20_000 {
            let draw = next(&mut random);
            if !live.is_empty() && (live.len() > 512 || draw & 3 == 0) {
                let index = draw as usize % live.len();
                let slot = live.swap_remove(index);
                assert!(slots[slot]);
                slots[slot] = false;
                counts[slot % 16] -= 1;
            } else {
                let color = match mode {
                    0 => 0,
                    1 => (draw >> 8) as usize & 15,
                    _ => (step / 500) % 16,
                };
                let vacant = slots
                    .iter()
                    .enumerate()
                    .find(|(index, used)| !**used && index % 16 == color)
                    .map(|(index, _)| index);
                let slot = match vacant {
                    Some(slot) => slot,
                    None => {
                        let first = slots.len();
                        slots.extend(std::iter::repeat_n(false, 512));
                        first + color
                    }
                };
                assert!(!slots[slot]);
                slots[slot] = true;
                live.push(slot);
                counts[color] += 1;
            }
            let current_required = counts.iter().map(|n| n.div_ceil(32)).max().unwrap();
            historical_required = historical_required.max(current_required);
            assert_eq!(slots.len() / 512, historical_required);
            assert_eq!(counts.iter().sum::<usize>(), live.len());
            assert_eq!(live.iter().copied().collect::<BTreeSet<_>>().len(), live.len());
            skew_examples += usize::from(current_required < historical_required);
            steps += 1;
        }
    }
    // Two live color-zero nodes can pin two slabs although the capacity lower
    // bound is one; a stable-address allocator cannot compact them for free.
    let survivors = [0_usize, 512];
    assert_eq!(survivors.len().div_ceil(32), 1);
    assert_eq!(survivors.iter().map(|s| s / 512).collect::<BTreeSet<_>>().len(), 2);
    (steps, skew_examples)
}

fn main() {
    let (pairs, feasible_worlds_no_common, higher_order) = robust_checks();
    let (families, supports) = observation_budget_checks();
    let (addresses, route_checks) = address_checks();
    let (allocator_steps, history_gap_steps) = allocator_history_checks();
    println!(
        "{{\"robust_world_pairs\":{pairs},\"individually_feasible_no_common\":{feasible_worlds_no_common},\"higher_order_subfamilies\":{higher_order},\"witness_budget_families\":{families},\"support_budget_cases\":{supports},\"address_cases\":{addresses},\"split_route_cases\":{route_checks},\"allocator_steps\":{allocator_steps},\"history_gap_steps\":{history_gap_steps},\"failures\":0}}"
    );
}
