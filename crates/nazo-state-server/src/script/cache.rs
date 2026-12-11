//! Source ownership and the exact 500-entry EVAL LRU. SCRIPT LOAD pins a source
//! without retaining a recency slot. Nodes and map storage are allocated only
//! when scripts are remembered; a default cache has no heap allocations.
use std::{collections::HashMap, num::NonZeroU16, sync::Arc};

const LIMIT: usize = 500;
type Hash = [u8; 40];

struct Entry {
    source: Arc<[u8]>,
    recent: Option<NonZeroU16>,
}

struct Recent {
    digest: [u8; 20],
    prev: u16,
    // A free node uses this field for the free-list successor.
    next: u16,
}

#[derive(Default)]
pub(super) struct Cache {
    // A boxed fixed-size key keeps one 40-byte key allocation, as before, but
    // does not put String's length and capacity beside every map entry.
    source: HashMap<Box<Hash>, Entry>,
    recent: Vec<Recent>,
    head: u16,
    tail: u16,
    free: u16,
}

impl Cache {
    pub(super) fn contains(&self, hash: &str) -> bool {
        let Ok(hash) = <&Hash>::try_from(hash.as_bytes()) else {
            return false;
        };
        self.source.contains_key(hash)
    }

    pub(super) fn lookup(&mut self, hash: &str) -> Option<Arc<[u8]>> {
        let hash = <&Hash>::try_from(hash.as_bytes()).ok()?;
        let entry = self.source.get(hash)?;
        let source = entry.source.clone();
        if let Some(slot) = entry.recent {
            self.touch(slot.get());
        }
        Some(source)
    }

    pub(super) fn remember(&mut self, hash: &str, code: &[u8], pin: bool) {
        // Only digest() identities enter this private insertion path. Queries
        // keep their existing spelling rules and can simply miss.
        let hash = <&Hash>::try_from(hash.as_bytes()).expect("SHA1 text length");
        if let Some(entry) = self.source.get_mut(hash) {
            let slot = if pin {
                entry.recent.take()
            } else {
                entry.recent
            };
            if let Some(slot) = slot {
                if pin {
                    self.unlink(slot.get());
                    self.node_mut(slot.get()).next = self.free;
                    self.free = slot.get();
                } else {
                    self.touch(slot.get());
                }
            }
            // Preserve the first source and never turn a pinned entry back
            // into an evictable entry, including a repeated EVAL.
            return;
        }

        let source = Arc::from(code);
        let key = Box::new(*hash);
        let recent = if pin {
            None
        } else {
            Some(self.insert_recent(hash))
        };
        let replaced = self.source.insert(key, Entry { source, recent });
        debug_assert!(replaced.is_none());
    }

    fn node(&self, slot: u16) -> &Recent {
        &self.recent[usize::from(slot) - 1]
    }

    fn node_mut(&mut self, slot: u16) -> &mut Recent {
        &mut self.recent[usize::from(slot) - 1]
    }

    fn unlink(&mut self, slot: u16) {
        let node = self.node(slot);
        let (prev, next) = (node.prev, node.next);
        if prev == 0 {
            self.head = next;
        } else {
            self.node_mut(prev).next = next;
        }
        if next == 0 {
            self.tail = prev;
        } else {
            self.node_mut(next).prev = prev;
        }
        let node = self.node_mut(slot);
        node.prev = 0;
        node.next = 0;
    }

    fn append(&mut self, slot: u16) {
        let tail = self.tail;
        let node = self.node_mut(slot);
        node.prev = tail;
        node.next = 0;
        if tail == 0 {
            self.head = slot;
        } else {
            self.node_mut(tail).next = slot;
        }
        self.tail = slot;
    }

    fn touch(&mut self, slot: u16) {
        if slot != self.tail {
            self.unlink(slot);
            self.append(slot);
        }
    }

    fn insert_recent(&mut self, hash: &Hash) -> NonZeroU16 {
        let digest = decode(hash);
        let slot = if self.free != 0 {
            let slot = self.free;
            self.free = self.node(slot).next;
            slot
        } else if self.recent.len() < LIMIT {
            self.recent.push(Recent {
                digest,
                prev: 0,
                next: 0,
            });
            self.recent.len() as u16
        } else {
            // All 500 slots are active. Reuse the victim's slot directly;
            // neither rollover nor repeated LOAD/pin can grow this arena.
            let slot = self.head;
            let hash = encode(&self.node(slot).digest);
            let removed = self.source.remove(&hash);
            debug_assert!(
                removed.is_some_and(|entry| entry.recent.map(NonZeroU16::get) == Some(slot))
            );
            self.unlink(slot);
            slot
        };
        *self.node_mut(slot) = Recent {
            digest,
            prev: 0,
            next: 0,
        };
        self.append(slot);
        NonZeroU16::new(slot).expect("nonzero recency slot")
    }
}

fn decode(hash: &Hash) -> [u8; 20] {
    fn nibble(byte: u8) -> u8 {
        match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            _ => panic!("canonical SHA1 text"),
        }
    }
    std::array::from_fn(|i| (nibble(hash[i * 2]) << 4) | nibble(hash[i * 2 + 1]))
}

fn encode(digest: &[u8; 20]) -> Hash {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    std::array::from_fn(|i| {
        let byte = digest[i / 2];
        HEX[usize::from(if i % 2 == 0 { byte >> 4 } else { byte & 15 })]
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{HashSet, VecDeque};

    // Independent reference: the parent's source map and ordered deque,
    // without any node indices, free list or digest encoding.
    #[derive(Default)]
    struct Model {
        source: HashMap<String, Vec<u8>>,
        lru: VecDeque<String>,
    }

    impl Model {
        fn remember(&mut self, hash: &str, code: &[u8], pin: bool) {
            let position = self.lru.iter().position(|v| v == hash);
            let seen = self.source.contains_key(hash);
            if let Some(i) = position {
                self.lru.remove(i);
            }
            if !seen {
                self.source.insert(hash.to_owned(), code.to_vec());
            }
            if !pin && (!seen || position.is_some()) {
                self.lru.push_back(hash.to_owned());
                if self.lru.len() > LIMIT {
                    self.source.remove(&self.lru.pop_front().unwrap());
                }
            }
        }

        fn lookup(&mut self, hash: &str) -> Option<&[u8]> {
            if let Some(i) = self.lru.iter().position(|v| v == hash) {
                let hash = self.lru.remove(i).unwrap();
                self.lru.push_back(hash);
            }
            self.source.get(hash).map(Vec::as_slice)
        }
    }

    fn hash(i: u64) -> String {
        format!("{i:040x}")
    }

    fn order(cache: &Cache) -> Vec<String> {
        let mut result = Vec::new();
        let mut slot = cache.head;
        while slot != 0 {
            assert!(result.len() < LIMIT, "recency cycle");
            let node = cache.node(slot);
            result.push(String::from_utf8(encode(&node.digest).to_vec()).unwrap());
            slot = node.next;
        }
        result
    }

    fn check(cache: &Cache, model: &Model) {
        assert_eq!(cache.source.len(), model.source.len());
        assert_eq!(order(cache), model.lru.iter().cloned().collect::<Vec<_>>());
        assert!(cache.recent.len() <= LIMIT);
        let mut seen = HashSet::new();
        let mut slot = cache.head;
        let mut prev = 0;
        while slot != 0 {
            assert!(seen.insert(slot));
            let node = cache.node(slot);
            assert_eq!(node.prev, prev);
            assert_eq!(
                cache.source.get(&encode(&node.digest)).unwrap().recent,
                NonZeroU16::new(slot)
            );
            prev = slot;
            slot = node.next;
        }
        assert_eq!(prev, cache.tail);
        slot = cache.free;
        while slot != 0 {
            assert!(seen.insert(slot), "active/free overlap or free-list cycle");
            let node = cache.node(slot);
            assert_eq!(node.prev, 0);
            slot = node.next;
        }
        assert_eq!(seen.len(), cache.recent.len(), "lost recency slots");
        let model_recent = model.lru.iter().map(String::as_str).collect::<HashSet<_>>();
        for (hash, code) in &model.source {
            let key = <&Hash>::try_from(hash.as_bytes()).unwrap();
            let actual = cache.source.get(key).unwrap();
            assert_eq!(actual.source.as_ref(), code);
            assert_eq!(
                actual.recent.is_some(),
                model_recent.contains(hash.as_str())
            );
        }
    }

    #[test]
    fn empty_cache_has_no_allocated_backing_and_compact_layout() {
        let cache = Cache::default();
        assert_eq!(cache.source.capacity(), 0);
        assert_eq!(cache.recent.capacity(), 0);
        assert_eq!(cache.head, 0);
        assert_eq!(cache.tail, 0);
        assert_eq!(cache.free, 0);
        assert_eq!(order(&cache).len(), 0);
        if cfg!(target_pointer_width = "64") {
            assert_eq!(std::mem::size_of::<Recent>(), 24);
            assert_eq!(std::mem::size_of::<(Box<Hash>, Entry)>(), 32);
            assert_eq!(std::mem::size_of::<Cache>(), 80);
        }
    }

    #[test]
    fn digest_round_trip_covers_every_byte_and_nibble() {
        for offset in 0..=255u8 {
            let digest = std::array::from_fn(|i| offset.wrapping_add(i as u8));
            let text = encode(&digest);
            assert_eq!(decode(&text), digest);
        }
    }

    #[test]
    fn exact_boundaries_promotion_pinning_and_query_spelling() {
        let mut cache = Cache::default();
        let mut model = Model::default();
        check(&cache, &model);
        for i in 0..500 {
            let key = hash(i);
            cache.remember(&key, &i.to_le_bytes(), false);
            model.remember(&key, &i.to_le_bytes(), false);
            if matches!(i, 0 | 498 | 499) {
                check(&cache, &model);
            }
        }
        assert_eq!(cache.lookup(&hash(0)).as_deref(), model.lookup(&hash(0)));
        cache.remember(&hash(500), b"new", false);
        model.remember(&hash(500), b"new", false);
        assert!(!cache.contains(&hash(1)));
        check(&cache, &model);

        cache.remember(&hash(0), b"replacement ignored", true);
        model.remember(&hash(0), b"replacement ignored", true);
        cache.remember(&hash(0), b"still pinned", false);
        model.remember(&hash(0), b"still pinned", false);
        cache.remember(&hash(0), b"pin again", true);
        model.remember(&hash(0), b"pin again", true);
        check(&cache, &model);

        let before = order(&cache);
        assert!(cache.contains(&hash(10)));
        assert!(!cache.contains(&hash(10).to_ascii_uppercase()));
        assert!(cache.lookup(&hash(10).to_ascii_uppercase()).is_none());
        assert!(!cache.contains("bad"));
        assert!(cache.lookup("bad").is_none());
        assert!(cache.lookup(&"g".repeat(40)).is_none());
        assert!(cache.lookup(&"é".repeat(20)).is_none());
        assert_eq!(order(&cache), before);
        check(&cache, &model);
    }

    #[test]
    fn source_owner_survives_eviction_and_flush() {
        let mut cache = Cache::default();
        let key = hash(0);
        cache.remember(&key, &[0, 0xff, 0, 1], false);
        let held = cache.lookup(&key).unwrap();
        let weak = Arc::downgrade(&held);
        cache.remember(&key, b"not a replacement", true);
        assert!(Arc::ptr_eq(&held, &cache.lookup(&key).unwrap()));
        cache = Cache::default();
        assert_eq!(held.as_ref(), &[0, 0xff, 0, 1]);
        assert!(weak.upgrade().is_some());
        drop(held);
        assert!(weak.upgrade().is_none());

        cache.remember(&key, b"evicted but held", false);
        let held = cache.lookup(&key).unwrap();
        let weak = Arc::downgrade(&held);
        for i in 1..=500 {
            cache.remember(&hash(i), b"other", false);
        }
        assert!(!cache.contains(&key));
        assert_eq!(held.as_ref(), b"evicted but held");
        drop(held);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn pinning_churn_reuses_all_slots_without_retaining_new_history() {
        let mut cache = Cache::default();
        for i in 0..500 {
            cache.remember(&hash(i), b"eval", false);
        }
        let capacity = cache.recent.capacity();
        for i in 0..500 {
            cache.remember(&hash(i), b"ignored pin", true);
        }
        assert_eq!(order(&cache).len(), 0);
        assert_eq!(cache.head, 0);
        assert_eq!(cache.tail, 0);
        for i in 500..20_500 {
            let key = hash(i);
            cache.remember(&key, b"eval", false);
            cache.remember(&key, b"pin", true);
            cache.remember(&key, b"repeat pin", true);
            assert_eq!(order(&cache).len(), 0);
            assert_eq!(cache.recent.len(), LIMIT);
            assert_eq!(cache.recent.capacity(), capacity);
        }
        for i in 20_500..22_000 {
            cache.remember(&hash(i), b"rollover", false);
        }
        assert_eq!(order(&cache).len(), LIMIT);
        assert_eq!(cache.recent.len(), LIMIT);
        assert_eq!(cache.recent.capacity(), capacity);
        assert!(cache.contains(&hash(0)));
        assert!(cache.contains(&hash(20_499)));
        assert!(!cache.contains(&hash(20_500)));
        assert!(cache.contains(&hash(21_999)));
    }

    #[test]
    fn million_operation_model_covers_churn_pins_misses_and_flush() {
        const STEPS: usize = 65_536;
        for mode in 0..4u64 {
            for seed in [1, 0x1234_5678, 0xdead_beef_1234, u64::MAX - 1] {
                let mut rng = seed;
                let mut cache = Cache::default();
                let mut model = Model::default();
                for step in 0..STEPS {
                    rng ^= rng << 13;
                    rng ^= rng >> 7;
                    rng ^= rng << 17;
                    let id = if mode == 0 && rng & 3 != 0 {
                        rng % 64
                    } else {
                        rng % 4096
                    };
                    let key = hash(id);
                    let code = [rng.to_le_bytes(), (step as u64).to_le_bytes()].concat();
                    let op = (rng >> 16) % 100;
                    if mode == 3 && op == 99 {
                        cache = Cache::default();
                        model = Model::default();
                    } else if op < if mode == 1 { 75 } else { 45 } {
                        cache.remember(&key, &code, false);
                        model.remember(&key, &code, false);
                    } else if op < if mode == 2 { 90 } else { 60 } {
                        cache.remember(&key, &code, true);
                        model.remember(&key, &code, true);
                    } else if op < 85 {
                        assert_eq!(cache.lookup(&key).as_deref(), model.lookup(&key));
                    } else if op < 95 {
                        assert_eq!(cache.contains(&key), model.source.contains_key(&key));
                    } else {
                        let missing = hash(1_000_000 + id);
                        assert!(cache.lookup(&missing).is_none());
                        assert!(model.lookup(&missing).is_none());
                    }
                    if step % 512 == 0 {
                        check(&cache, &model);
                    }
                }
                check(&cache, &model);
            }
        }
    }
}
