//! Native owner-pointer permutation bridge to the pinned #26 family.
//! The addresses are only ordered as opaque unique labels; no pointer is
//! reconstructed or dereferenced. Moving an owner must move its header tag too.
//! FAMILY is copied unchanged from #34 parent 1778a609, generated from #26
//! 9ab062fb5cf074a67ec35a49772ce7c636f48e9d; 79 rows / 316 immutable bytes.

static FAMILY: [[i8; 4]; 79] = [
    [-1, -1, -1, -1],
    [-1, -1, -1, 0],
    [-1, -1, 1, -1],
    [-1, -1, 2, 0],
    [-1, 0, 1, -1],
    [-1, 1, -1, 0],
    [-1, 1, 2, -1],
    [-1, 3, 4, 0],
    [0, 3, -1, 1],
    [0, 3, 2, 1],
    [0, 5, 3, -1],
    [0, 5, 4, 3],
    [0, 5, 6, 3],
    [0, 7, 5, 3],
    [1, -1, -1, 3],
    [1, -1, 5, 3],
    [1, 0, 2, 5],
    [1, 2, -1, 5],
    [1, 3, 0, -1],
    [1, 3, 2, -1],
    [1, 3, 4, -1],
    [1, 3, 4, 5],
    [1, 3, 4, 7],
    [1, 3, 6, 5],
    [1, 5, 0, 3],
    [1, 5, 2, 3],
    [1, 5, 2, 6],
    [1, 7, 2, 5],
    [2, -1, 0, 5],
    [2, -1, 3, 1],
    [2, 0, -1, 1],
    [2, 0, 1, -1],
    [2, 0, 1, 4],
    [2, 0, 5, 1],
    [2, 1, -1, 4],
    [2, 1, 4, 3],
    [2, 1, 4, 6],
    [2, 3, -1, 0],
    [2, 3, 0, -1],
    [2, 3, 1, 0],
    [2, 3, 5, 1],
    [2, 4, 1, 7],
    [2, 5, 1, -1],
    [2, 5, 1, 4],
    [2, 5, 3, 0],
    [2, 5, 6, 1],
    [2, 7, 0, 5],
    [2, 7, 5, 1],
    [3, -1, -1, 1],
    [3, -1, 0, -1],
    [3, -1, 5, 1],
    [3, 0, -1, -1],
    [3, 1, 7, 5],
    [3, 5, 0, 1],
    [3, 5, 0, 2],
    [3, 5, 4, 0],
    [4, -1, 3, 1],
    [4, 0, 2, -1],
    [4, 0, 3, 7],
    [4, 1, 2, 3],
    [4, 1, 2, 5],
    [4, 2, 3, 0],
    [4, 3, -1, 0],
    [4, 3, 0, 1],
    [4, 3, 0, 2],
    [4, 3, 0, 7],
    [4, 3, 6, 1],
    [4, 5, 0, 2],
    [4, 5, 3, 1],
    [4, 7, 0, 2],
    [4, 7, 3, 1],
    [5, -1, 0, 3],
    [5, 1, 7, 3],
    [6, 0, 2, 4],
    [6, 1, 5, 3],
    [6, 3, 4, 0],
    [6, 5, 0, 2],
    [6, 5, 3, 0],
    [7, 3, 0, 5],
];

/// Direct survivor transfers, applied in the listed source-to-vacancy order.
/// For remove, clear the removed owner before applying these moves.
/// For insert, place the new owner at insertion_slot after all moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub moves: [(usize, usize); 2],
    pub move_count: usize,
    pub insertion_slot: Option<usize>,
}

fn ranks(addresses: [usize; 4]) -> [i8; 4] {
    std::array::from_fn(|i| {
        if addresses[i] == 0 {
            -1
        } else {
            addresses
                .iter()
                .filter(|&&a| a != 0 && a < addresses[i])
                .count() as i8
        }
    })
}

fn row(addresses: [usize; 4]) -> &'static [i8; 4] {
    let visible = ranks(addresses);
    FAMILY
        .iter()
        .find(|row| {
            (0..4).all(|i| {
                if row[i] < 0 {
                    visible[i] < 0
                } else {
                    visible[i] == row[i] / 2
                }
            })
        })
        .expect("pointer permutation outside inherited family")
}

/// Hidden home bits, indexed by physical slot. Empty slots have bit zero.
pub fn homes(addresses: [usize; 4]) -> u8 {
    row(addresses)
        .iter()
        .enumerate()
        .fold(0, |bits, (i, &entry)| {
            bits | if entry < 0 {
                0
            } else {
                ((entry & 1) as u8) << i
            }
        })
}

fn choose(
    old: [usize; 4],
    labels: [usize; 4],
    desired_homes: [u8; 4],
    len: usize,
    new_address: usize,
    removed: Option<usize>,
) -> Plan {
    // The inherited family is small and immutable. Start with a transparent
    // exact controller; do not claim its table scan to be free CPU work.
    for budget in 0..=2 {
        for candidate in &FAMILY {
            if candidate.iter().filter(|&&e| e >= 0).count() != len {
                continue;
            }
            let mut destination = [0; 4];
            let mut used = 0_u8;
            let mut fits = true;
            for (slot, &entry) in candidate.iter().enumerate() {
                if entry < 0 {
                    continue;
                }
                let rank = (entry / 2) as usize;
                if rank >= len
                    || used & (1 << rank) != 0
                    || (entry & 1) as u8 != desired_homes[rank]
                {
                    fits = false;
                    break;
                }
                used |= 1 << rank;
                destination[slot] = labels[rank];
            }
            if !fits {
                continue;
            }
            let moved = old
                .iter()
                .enumerate()
                .filter(|&(s, &a)| a != 0 && Some(s) != removed && destination[s] != a)
                .count();
            if moved != budget {
                continue;
            }
            let mut current = old;
            if let Some(s) = removed {
                current[s] = 0;
            }
            let mut plan = Plan {
                moves: [(0, 0); 2],
                move_count: 0,
                insertion_slot: None,
            };
            for _ in 0..moved {
                let step = (0..4).find_map(|source| {
                    let address = current[source];
                    if address == 0 || destination[source] == address {
                        return None;
                    }
                    let target = destination.iter().position(|&a| a == address)?;
                    (current[target] == 0).then_some((source, target))
                });
                let Some((source, target)) = step else {
                    fits = false;
                    break;
                };
                plan.moves[plan.move_count] = (source, target);
                plan.move_count += 1;
                current[target] = current[source];
                current[source] = 0;
            }
            if !fits {
                continue;
            }
            if new_address != 0 {
                let target = destination.iter().position(|&a| a == new_address).unwrap();
                if current[target] != 0 {
                    continue;
                }
                plan.insertion_slot = Some(target);
                current[target] = new_address;
            }
            if current == destination {
                return plan;
            }
        }
    }
    unreachable!("inherited closure guarantees a two-vacancy successor")
}

/// Plan adding one fresh, nonzero, distinct native allocation address.
pub fn insert(addresses: [usize; 4], new_address: usize, home: u8) -> Plan {
    assert!(new_address != 0 && !addresses.contains(&new_address) && home <= 1);
    let old_homes = homes(addresses);
    let mut labels = [0; 4];
    let mut len = 0;
    for address in addresses.into_iter().filter(|&a| a != 0) {
        labels[len] = address;
        len += 1;
    }
    assert!(len < 4);
    labels[len] = new_address;
    len += 1;
    labels[..len].sort_unstable();
    let desired_homes = std::array::from_fn(|rank| {
        if rank >= len {
            0
        } else if labels[rank] == new_address {
            home
        } else {
            let slot = addresses.iter().position(|&a| a == labels[rank]).unwrap();
            (old_homes >> slot) & 1
        }
    });
    choose(addresses, labels, desired_homes, len, new_address, None)
}

/// Plan removal of the exact owner currently at slot.
pub fn remove(addresses: [usize; 4], slot: usize) -> Plan {
    assert!(slot < 4 && addresses[slot] != 0);
    let old_homes = homes(addresses);
    let mut labels = [0; 4];
    let mut len = 0;
    for (s, &address) in addresses.iter().enumerate() {
        if address != 0 && s != slot {
            labels[len] = address;
            len += 1;
        }
    }
    labels[..len].sort_unstable();
    let desired_homes = std::array::from_fn(|rank| {
        if rank >= len {
            0
        } else {
            let old_slot = addresses.iter().position(|&a| a == labels[rank]).unwrap();
            (old_homes >> old_slot) & 1
        }
    });
    choose(addresses, labels, desired_homes, len, 0, Some(slot))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn apply(state: &mut [usize; 4], plan: Plan, new_address: usize, removed: Option<usize>) {
        if let Some(s) = removed {
            state[s] = 0;
        }
        assert!(plan.move_count <= 2);
        for &(source, target) in &plan.moves[..plan.move_count] {
            assert_eq!(state[target], 0);
            assert_ne!(state[source], 0);
            state[target] = state[source];
            state[source] = 0;
        }
        if let Some(s) = plan.insertion_slot {
            assert_eq!(state[s], 0);
            state[s] = new_address;
        } else {
            assert_eq!(new_address, 0);
        }
    }

    fn logical(state: [usize; 4]) -> BTreeMap<usize, u8> {
        let hidden = homes(state);
        state
            .into_iter()
            .enumerate()
            .filter(|&(_, a)| a != 0)
            .map(|(s, a)| (a, (hidden >> s) & 1))
            .collect()
    }

    #[test]
    fn all_unique_label_states_and_transitions() {
        let alphabet = [1, 3, 17, 0x1000, usize::MAX - 1];
        let mut states = 0;
        let mut requests = 0;
        // Distinct pointer labels only: repeated residue rows of the inherited
        // family are irrelevant, but every arbitrary hidden-bit assignment
        // remains represented by its unique-label rows.
        for &a in &[0, 1, 3, 17, 0x1000, usize::MAX - 1] {
            for &b in &[0, 1, 3, 17, 0x1000, usize::MAX - 1] {
                for &c in &[0, 1, 3, 17, 0x1000, usize::MAX - 1] {
                    for &d in &[0, 1, 3, 17, 0x1000, usize::MAX - 1] {
                        let state = [a, b, c, d];
                        if (0..4).any(|i| state[i] != 0 && (i + 1..4).any(|j| state[i] == state[j]))
                        {
                            continue;
                        }
                        let r = ranks(state);
                        let admitted = FAMILY.iter().any(|f| {
                            (0..4).all(|i| if f[i] < 0 { r[i] < 0 } else { f[i] / 2 == r[i] })
                        });
                        if !admitted {
                            continue;
                        }
                        states += 1;
                        let old = logical(state);
                        for (slot, &address) in state.iter().enumerate() {
                            if address == 0 {
                                continue;
                            }
                            let plan = remove(state, slot);
                            let mut next = state;
                            apply(&mut next, plan, 0, Some(slot));
                            let mut expected = old.clone();
                            expected.remove(&address);
                            assert_eq!(logical(next), expected);
                            requests += 1;
                        }
                        if old.len() == 4 {
                            continue;
                        }
                        for address in alphabet {
                            if old.contains_key(&address) {
                                continue;
                            }
                            for home in 0..=1 {
                                let plan = insert(state, address, home);
                                let mut next = state;
                                apply(&mut next, plan, address, None);
                                let mut expected = old.clone();
                                expected.insert(address, home);
                                assert_eq!(logical(next), expected);
                                requests += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(states > 100 && requests > 1_000);
        println!("pointer states={states}, requests={requests}");
    }

    #[test]
    fn every_independent_four_pointer_bit_assignment_is_admitted() {
        let pointers = [8, 64, 4096, usize::MAX - 15];
        for bits in 0..16 {
            let mut state = [0; 4];
            for (rank, pointer) in pointers.into_iter().enumerate() {
                let plan = insert(state, pointer, (bits >> rank) & 1);
                apply(&mut state, plan, pointer, None);
            }
            let expected: BTreeMap<_, _> = pointers
                .into_iter()
                .enumerate()
                .map(|(rank, p)| (p, (bits >> rank) & 1))
                .collect();
            assert_eq!(logical(state), expected);
        }
    }

    #[test]
    fn real_allocation_addresses_and_reuse_preserve_opaque_identity() {
        let mut state = [0; 4];
        let mut owners: [Option<Box<[u64; 8]>>; 4] = std::array::from_fn(|_| None);
        let mut expected = BTreeMap::new();
        for step in 0..2_000_u64 {
            if step % 3 == 0 || owners.iter().all(Option::is_some) {
                if let Some(slot) = owners.iter().position(Option::is_some) {
                    let plan = remove(state, slot);
                    let old_address = state[slot];
                    drop(owners[slot].take());
                    state[slot] = 0;
                    for &(from, to) in &plan.moves[..plan.move_count] {
                        assert!(owners[to].is_none());
                        owners[to] = owners[from].take();
                        state[to] = state[from];
                        state[from] = 0;
                    }
                    expected.remove(&old_address);
                }
            } else {
                let owner = Box::new([step; 8]);
                let address = std::ptr::from_ref(owner.as_ref()).addr();
                let bit = (step & 1) as u8;
                let plan = insert(state, address, bit);
                for &(from, to) in &plan.moves[..plan.move_count] {
                    assert!(owners[to].is_none());
                    owners[to] = owners[from].take();
                    state[to] = state[from];
                    state[from] = 0;
                }
                let to = plan.insertion_slot.unwrap();
                owners[to] = Some(owner);
                state[to] = address;
                expected.insert(address, bit);
            }
            assert_eq!(logical(state), expected);
            for (slot, owner) in owners.iter().enumerate() {
                assert_eq!(
                    owner
                        .as_ref()
                        .map_or(0, |o| std::ptr::from_ref(o.as_ref()).addr()),
                    state[slot]
                );
            }
        }
    }
}
