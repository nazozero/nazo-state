//! A finite four-slot, four-residue mathematical prototype, not an engine.
//! Exact Rust 1.100.0 / Edition 2024. No unsafe, dependencies or V: Clone.
//! The only persistent dynamic metadata is one bool (one byte in Rust).
//! Winning membership is 160 bytes of fixed shared program data.

#![forbid(unsafe_code)]

use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

const MASKS: [[u8; 4]; 2] = [[3, 5, 9, 3], [3, 5, 6, 3]];
// Bit index: selector*625 + sum(q_at_slot*5^slot), where empty is digit 4.
// Generated from selector-certificate.json (sha256 recorded in THEORY.md).
const WINNING: [u64; 20] = [
    0x0ffa15ef78000000,
    0xdf3fecefdffff76e,
    0xc00f76bd073e7781,
    0xebf7b03df3bc0efd,
    0x9837acc739c6e7b5,
    0xff6e7b96b73daf5b,
    0xb707fd0af7bcfdff,
    0xffcf9ff670000003,
    0x7ea0ff3b1ef716af,
    0x0001fbfffeb57ffe,
    0xeedc1ff42bdef000,
    0xef03be7fd9dfbfff,
    0x1dfb801eed7a0e7c,
    0xcf6bd7ef607be778,
    0x5eb7306f598e738d,
    0xfbfffedcf72d6e7b,
    0x00076e0ffa15ef79,
    0x2d5fff9f3fece000,
    0xfffcfd41fe763dee,
    0x00000003f7fffd6a,
];

#[derive(Clone, Copy)]
struct Plan {
    selector: bool,
    keys: [Option<u8>; 4],
    probes: u32,
}

struct Record<V> {
    residue: u8,
    value: V,
}

struct Region<V> {
    slots: [Option<Record<V>>; 4],
    selector: bool,
}

fn home(selector: bool, residue: u8, slot: usize) -> u8 {
    1 - ((MASKS[usize::from(selector)][usize::from(residue)] >> slot) & 1)
}

fn visible_index(selector: bool, keys: &[Option<u8>; 4]) -> usize {
    let mut code = usize::from(selector) * 625;
    let mut factor = 1;
    for key in keys {
        code += key.map_or(4, |k| usize::from(k / 2)) * factor;
        factor *= 5;
    }
    code
}

fn admitted(selector: bool, keys: &[Option<u8>; 4]) -> bool {
    // A bitset hit alone cannot justify reinterpreting an opaque value's home.
    for (slot, key) in keys.iter().enumerate() {
        if let Some(k) = key
            && home(selector, k / 2, slot) != k % 2
        {
            return false;
        }
    }
    let code = visible_index(selector, keys);
    (WINNING[code / 64] >> (code % 64)) & 1 != 0
}

fn try_plan(old_selector: bool, keys: [Option<u8>; 4], probes: &mut u32) -> Option<Plan> {
    for selector in [old_selector, !old_selector] {
        *probes += 1;
        if admitted(selector, &keys) {
            return Some(Plan { selector, keys, probes: *probes });
        }
    }
    None
}

fn plan_insert(selector: bool, keys: [Option<u8>; 4], key: u8) -> Option<Plan> {
    let mut probes = 0;
    for empty in 0..4 {
        if keys[empty].is_none() {
            let mut after = keys;
            after[empty] = Some(key);
            if let Some(plan) = try_plan(selector, after, &mut probes) {
                return Some(plan);
            }
        }
    }
    for source in 0..4 {
        if keys[source].is_none() {
            continue;
        }
        for destination in 0..4 {
            if keys[destination].is_some() {
                continue;
            }
            let mut moved = keys;
            moved[destination] = moved[source].take();
            for new_slot in 0..4 {
                if moved[new_slot].is_none() {
                    let mut after = moved;
                    after[new_slot] = Some(key);
                    if let Some(plan) = try_plan(selector, after, &mut probes) {
                        return Some(plan);
                    }
                }
            }
        }
    }
    None
}

fn plan_remove(selector: bool, mut keys: [Option<u8>; 4], removed_slot: usize) -> Plan {
    keys[removed_slot] = None;
    let mut probes = 0;
    if let Some(plan) = try_plan(selector, keys, &mut probes) {
        return plan;
    }
    for source in 0..4 {
        if keys[source].is_none() {
            continue;
        }
        for destination in 0..4 {
            if keys[destination].is_none() {
                let mut after = keys;
                after[destination] = after[source].take();
                if let Some(plan) = try_plan(selector, after, &mut probes) {
                    return plan;
                }
            }
        }
    }
    unreachable!("the certified closed family has a deletion successor")
}

impl<V> Region<V> {
    fn new() -> Self {
        Self { slots: std::array::from_fn(|_| None), selector: false }
    }

    fn keys(&self) -> [Option<u8>; 4] {
        std::array::from_fn(|p| self.slots[p].as_ref().map(|r|
            2 * r.residue + home(self.selector, r.residue, p)))
    }

    fn find(&self, key: u8) -> Option<usize> {
        assert!(key < 8, "this mathematical model has eight exact keys");
        let residue = key / 2;
        let allowed = if key % 2 == 0 {
            MASKS[usize::from(self.selector)][usize::from(residue)]
        } else {
            MASKS[usize::from(self.selector)][usize::from(residue)] ^ 15
        };
        (0..4).find(|&slot| allowed & (1 << slot) != 0
            && self.slots[slot].as_ref().is_some_and(|r| r.residue == residue))
    }

    fn get(&self, key: u8) -> Option<&V> {
        self.find(key).map(|slot| &self.slots[slot].as_ref().unwrap().value)
    }

    // At most one surviving record changes slot. No V bytes are interpreted.
    fn move_survivor(&mut self, before: [Option<u8>; 4], after: [Option<u8>; 4]) {
        for source in 0..4 {
            if let Some(key) = before[source]
                && let Some(destination) = after.iter().position(|&k| k == Some(key))
                && source != destination
            {
                assert!(self.slots[destination].is_none());
                self.slots[destination] = self.slots[source].take();
                return;
            }
        }
    }

    fn put(&mut self, key: u8, value: V) -> Result<Option<V>, V> {
        if let Some(slot) = self.find(key) {
            return Ok(Some(std::mem::replace(
                &mut self.slots[slot].as_mut().unwrap().value, value)));
        }
        let before = self.keys();
        let Some(plan) = plan_insert(self.selector, before, key) else {
            return Err(value);
        };
        self.move_survivor(before, plan.keys);
        let new_slot = plan.keys.iter().position(|&k| k == Some(key)).unwrap();
        assert!(self.slots[new_slot].is_none());
        self.slots[new_slot] = Some(Record { residue: key / 2, value });
        self.selector = plan.selector;
        Ok(None)
    }

    fn remove(&mut self, key: u8) -> Option<V> {
        let slot = self.find(key)?;
        let before = self.keys();
        let plan = plan_remove(self.selector, before, slot);
        let removed = self.slots[slot].take().unwrap().value;
        self.move_survivor(before, plan.keys);
        self.selector = plan.selector;
        Some(removed)
    }
}

// The following payload is a validation oracle, never read by Region's logic.
// It intentionally does not implement Clone.
struct Payload {
    key: u8,
    heap: Box<u64>,
    drops: Arc<AtomicUsize>,
}

impl Drop for Payload {
    fn drop(&mut self) {
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}

fn make_payload(key: u8, created: &mut usize, drops: &Arc<AtomicUsize>) -> Payload {
    *created += 1;
    Payload { key, heap: Box::new(*created as u64), drops: Arc::clone(drops) }
}

fn load_checked(keys: [Option<u8>; 4], selector: bool,
                created: &mut usize, drops: &Arc<AtomicUsize>) -> Region<Payload> {
    assert!(admitted(selector, &keys));
    Region {
        slots: std::array::from_fn(|p| keys[p].map(|key| Record {
            residue: key / 2, value: make_payload(key, created, drops),
        })),
        selector,
    }
}

fn addresses(region: &Region<Payload>) -> [Option<usize>; 8] {
    std::array::from_fn(|k| region.get(k as u8).map(|v| std::ptr::from_ref(&*v.heap) as usize))
}

fn verify(region: &Region<Payload>, before: [Option<u8>; 4], old: [Option<usize>; 8],
          changed: u8, inserted: bool) -> usize {
    let after = region.keys();
    assert!(admitted(region.selector, &after));
    let mut moved = 0;
    for key in 0..8 {
        let was = before.contains(&Some(key));
        let now = after.contains(&Some(key));
        assert_eq!(now, if key == changed { inserted } else { was });
        if let Some(value) = region.get(key) {
            assert_eq!(value.key, key, "opaque payload association changed");
            if key != changed {
                assert_eq!(Some(std::ptr::from_ref(&*value.heap) as usize), old[usize::from(key)]);
                moved += usize::from(before.iter().position(|&k| k == Some(key))
                    != after.iter().position(|&k| k == Some(key)));
            }
        }
    }
    assert!(moved <= 1);
    moved
}

fn main() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut created = 0;
    let mut states = 0;
    let mut requests = 0;
    let mut membership_requests = 0;
    let mut maximum_moves = 0;
    let mut maximum_selector_writes = 0;
    let mut max_insert_candidates = 0;
    let mut max_delete_candidates = 0;
    let initial: Region<Payload> = Region::new();
    assert!(admitted(initial.selector, &initial.keys()));
    drop(initial);
    for selector in [false, true] {
        for mut code in 0..625 {
            let keys: [Option<u8>; 4] = std::array::from_fn(|p| {
                let residue = (code % 5) as u8;
                code /= 5;
                (residue < 4).then(|| 2 * residue + home(selector, residue, p))
            });
            let mut seen = 0u8;
            if keys.iter().flatten().any(|&k| {
                let duplicate = seen & (1 << k) != 0;
                seen |= 1 << k;
                duplicate
            }) || !admitted(selector, &keys) {
                continue;
            }
            states += 1;
            for key in 0..8u8 {
                let present = keys.contains(&Some(key));
                let mut region = load_checked(keys, selector, &mut created, &drops);
                let before_addresses = addresses(&region);
                assert_eq!(region.get(key).is_some(), present);
                requests += 1;
                let value = make_payload(key, &mut created, &drops);
                let result = region.put(key, value);
                requests += 1;
                if present {
                    let previous = result.ok().flatten().unwrap();
                    assert_eq!(previous.key, key);
                    assert_eq!(region.keys(), keys);
                    assert_eq!(region.selector, selector);
                } else if keys.contains(&None) {
                    assert!(matches!(result, Ok(None)));
                    let plan = plan_insert(selector, keys, key).unwrap();
                    max_insert_candidates = max_insert_candidates.max(plan.probes);
                    maximum_moves = maximum_moves.max(verify(&region, keys, before_addresses, key, true));
                    maximum_selector_writes = maximum_selector_writes.max(usize::from(region.selector != selector));
                    membership_requests += 1;
                } else {
                    assert!(result.is_err());
                    assert_eq!(region.keys(), keys);
                    assert_eq!(region.selector, selector);
                }
                drop(region);
                let mut region = load_checked(keys, selector, &mut created, &drops);
                let before_addresses = addresses(&region);
                let removed = region.remove(key);
                requests += 1;
                assert_eq!(removed.is_some(), present);
                if present {
                    assert_eq!(removed.as_ref().unwrap().key, key);
                    let slot = keys.iter().position(|&k| k == Some(key)).unwrap();
                    max_delete_candidates = max_delete_candidates.max(plan_remove(selector, keys, slot).probes);
                    maximum_moves = maximum_moves.max(verify(&region, keys, before_addresses, key, false));
                    maximum_selector_writes = maximum_selector_writes.max(usize::from(region.selector != selector));
                    membership_requests += 1;
                } else {
                    assert_eq!(region.keys(), keys);
                    assert_eq!(region.selector, selector);
                }
            }
        }
    }
    assert_eq!(states, 782);
    assert_eq!(requests, 18_768);
    assert_eq!(membership_requests, 5_184);
    assert_eq!(created, drops.load(Ordering::Relaxed));
    println!("{{\"physical_winning_states\":{states},\"requests\":{requests},\"membership_requests\":{membership_requests},\"maximum_survivor_moves\":{maximum_moves},\"maximum_selector_bit_writes\":{maximum_selector_writes},\"max_insert_candidate_tests\":{max_insert_candidates},\"max_delete_candidate_tests\":{max_delete_candidates},\"shared_membership_bytes\":{},\"stored_selector_bytes\":{},\"region_u64_bytes\":{},\"payloads_created_and_dropped\":{created},\"native_heap_addresses_preserved\":true}}",
        std::mem::size_of_val(&WINNING), std::mem::size_of::<bool>(),
        std::mem::size_of::<Region<u64>>());
}
