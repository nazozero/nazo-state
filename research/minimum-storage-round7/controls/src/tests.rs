use super::*;
use std::collections::{BTreeMap, hash_map::DefaultHasher};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

type S = BuildHasherDefault<DefaultHasher>;

#[derive(Debug, Eq, PartialEq)]
struct Collision(u64);
impl Hash for Collision {
    fn hash<H: Hasher>(&self, state: &mut H) {
        state.write_u64(1);
    }
}

struct Native {
    id: usize,
    payload: Vec<u8>,
    drops: Arc<AtomicUsize>,
}
impl Drop for Native {
    fn drop(&mut self) {
        assert_eq!(self.payload, vec![(self.id % 251) as u8; 17]);
        self.drops.fetch_add(1, Ordering::Relaxed);
    }
}
fn native(id: usize, drops: &Arc<AtomicUsize>) -> Native {
    Native {
        id,
        payload: vec![(id % 251) as u8; 17],
        drops: drops.clone(),
    }
}

fn collision_lifecycle<M: Dictionary<Collision, Native, S>>() {
    let drops = Arc::new(AtomicUsize::new(0));
    let mut m = M::new(0, S::default());
    for i in 0..96 {
        assert!(m.insert(Collision(i), native(i as usize, &drops)).is_none());
    }
    m.reserve(400);
    for i in 0..96 {
        assert_eq!(m.read(&Collision(i), |v| v.map(|v| v.id)), Some(i as usize));
    }
    assert!(m.read(&Collision(96), |v| v.is_none()));
    let extracted = m.remove(&Collision(19)).unwrap();
    assert_eq!(extracted.id, 19);
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    let replaced = m.insert(Collision(35), native(135, &drops)).unwrap();
    assert_eq!(replaced.id, 35);
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    drop(extracted);
    drop(replaced);
    assert_eq!(drops.load(Ordering::Relaxed), 2);
    for i in 0..80 {
        drop(m.remove(&Collision(i)));
    }
    m.shrink_to_fit();
    for i in 80..96 {
        assert_eq!(m.read(&Collision(i), |v| v.map(|v| v.id)), Some(i as usize));
    }
    drop(m);
    assert_eq!(drops.load(Ordering::Relaxed), 97);
}

fn differential<M: Dictionary<u64, Vec<u8>, S>>() {
    let mut m = M::new(3, S::default());
    let mut reference = BTreeMap::new();
    let mut state = 0x5f8d_0927_abc1_930du64;
    for step in 0..20_000 {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let key = state % 257;
        match state >> 60 {
            0..=7 => {
                let value = state.to_le_bytes().to_vec();
                assert_eq!(m.insert(key, value.clone()), reference.insert(key, value));
            }
            8..=11 => assert_eq!(m.remove(&key), reference.remove(&key)),
            _ => assert_eq!(m.read(&key, |v| v.cloned()), reference.get(&key).cloned()),
        }
        if step % 997 == 0 {
            m.reserve(400);
        }
        if step % 733 == 0 {
            m.shrink_to_fit();
        }
        assert_eq!(m.len(), reference.len());
    }
    for key in 0..300 {
        assert_eq!(m.read(&key, |v| v.cloned()), reference.get(&key).cloned());
    }
}

#[test]
fn full_collisions_and_native_lifecycle() {
    collision_lifecycle::<Direct<_, _, _>>();
    collision_lifecycle::<Lean<_, _, _>>();
    collision_lifecycle::<Cached<_, _, _, false, false>>();
    collision_lifecycle::<Cached<_, _, _, false, true>>();
    collision_lifecycle::<Cached<_, _, _, true, false>>();
    collision_lifecycle::<Cached<_, _, _, true, true>>();
    collision_lifecycle::<LazyCached<_, _, _>>();
}

#[test]
fn differential_growth_shrink_churn() {
    differential::<Direct<_, _, _>>();
    differential::<Lean<_, _, _>>();
    differential::<Cached<_, _, _, false, false>>();
    differential::<Cached<_, _, _, false, true>>();
    differential::<Cached<_, _, _, true, false>>();
    differential::<Cached<_, _, _, true, true>>();
    differential::<LazyCached<_, _, _>>();
}

#[test]
fn cached_layout_is_identical_across_switches() {
    let sizes = [
        Cached::<Vec<u8>, [u8; 32], S, false, false>::record_size(),
        Cached::<Vec<u8>, [u8; 32], S, false, true>::record_size(),
        Cached::<Vec<u8>, [u8; 32], S, true, false>::record_size(),
        Cached::<Vec<u8>, [u8; 32], S, true, true>::record_size(),
        LazyCached::<Vec<u8>, [u8; 32], S>::record_size(),
    ];
    assert!(sizes.iter().all(|s| *s == sizes[0]));
    assert_eq!(sizes[0], 64);
    assert_eq!(Lean::<Vec<u8>, [u8; 32], S>::record_size(), 56);
}

#[test]
fn entry_reserves_before_hit_but_lazy_insertion_does_not() {
    let mut eager = Cached::<u64, u64, S, true, false>::new(56, S::default());
    let mut lazy = LazyCached::<u64, u64, S>::new(56, S::default());
    let capacity = eager.capacity();
    assert_eq!(lazy.capacity(), capacity);
    for i in 0..capacity as u64 {
        eager.insert(i, i);
        lazy.insert(i, i);
    }
    let eager_before = eager.allocation_size();
    let lazy_before = lazy.allocation_size();
    assert_eq!(eager_before, lazy_before);
    assert_eq!(eager.insert(5, 55), Some(5));
    assert_eq!(lazy.insert(5, 55), Some(5));
    assert!(eager.capacity() > capacity);
    assert!(eager.allocation_size() > eager_before);
    assert_eq!(lazy.capacity(), capacity);
    assert_eq!(lazy.allocation_size(), lazy_before);
    for i in 0..capacity as u64 {
        let expected = if i == 5 { 55 } else { i };
        assert_eq!(eager.read(&i, |v| v.copied()), Some(expected));
        assert_eq!(lazy.read(&i, |v| v.copied()), Some(expected));
    }
}
