//! Sequential research fixture, not a production concurrent dictionary.
//! Modes: 0 = joint eligibility projection, 1 = same family with native finder,
//! 2 = unconstrained 15-bit projection refreshed on resize, 3 = unconstrained
//! future-route window retained across resize until its information is exhausted.
//! Full-key equality is mandatory after every candidate match.

use std::hash::{BuildHasher, Hasher};
use std::mem::{replace, size_of};

const REGIONS: usize = 3;
const WIDTH: usize = 8;
const SLOTS: usize = REGIONS * WIDTH;
const TARGET: usize = 18;
const PRESENT: u16 = 1 << 15;

#[derive(Clone, Default)]
pub struct FastBuild;

pub struct FastHasher(u64);

/// Reproducible non-cryptographic test hasher; not a HashDoS guarantee.
#[inline]
pub fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

impl BuildHasher for FastBuild {
    type Hasher = FastHasher;
    fn build_hasher(&self) -> FastHasher {
        FastHasher(0x9e37_79b9_7f4a_7c15)
    }
}

impl Hasher for FastHasher {
    fn finish(&self) -> u64 {
        mix(self.0)
    }
    fn write(&mut self, bytes: &[u8]) {
        let (chunks, remainder) = bytes.as_chunks::<8>();
        for chunk in chunks {
            self.0 = mix(self.0 ^ u64::from_le_bytes(*chunk));
        }
        let mut tail = [0; 8];
        tail[..remainder.len()].copy_from_slice(remainder);
        self.0 = mix(self.0 ^ u64::from_le_bytes(tail) ^ bytes.len() as u64);
    }
    fn write_u64(&mut self, value: u64) {
        self.0 ^= value;
    }
}

/// All controls store this same native object, including the overflow link.
pub struct Node<K, V> {
    pub hash: u64,
    pub key: K,
    pub value: V,
    pub next: Option<Box<Node<K, V>>>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub moved_owners: u64,
    pub finder_native_hash_reads: u64,
    pub migration_native_hash_reads: u64,
    pub migration_projected_routes: u64,
    pub spill_promote_scans: u64,
    pub spill_insertions: u64,
    pub rebuilds: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Footprint {
    pub directory_bytes: usize,
    pub node_bytes: usize,
    pub main_records: usize,
    pub overflow_records: usize,
    pub tiles: usize,
    pub tag_bits_remaining: usize,
}

#[repr(C, align(64))]
struct Header<K, V> {
    tags: [u16; SLOTS],
    overflow: Option<Box<Node<K, V>>>,
    spill_len: usize,
}

#[repr(C, align(64))]
struct Tile<K, V> {
    header: Header<K, V>,
    owners: [OwnerRegion<K, V>; REGIONS],
}

type OwnerRegion<K, V> = [Option<Box<Node<K, V>>>; WIDTH];

#[derive(Clone, Copy, Debug)]
struct Plan {
    empty: usize,
    sources: [usize; REGIONS - 1],
    moves: usize,
}

/// Two mask bits per u16 lane, exactly matching SSE2 byte movemask semantics.
/// The exact comparison (unlike a borrow-based zero-byte heuristic) may also
/// safely identify vacancies and therefore legal movement destinations.
#[inline]
fn matches(tags: &[u16; SLOTS], tag: u16) -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{
            _mm_cmpeq_epi16, _mm_loadu_si128, _mm_movemask_epi8, _mm_set1_epi16,
        };
        // SAFETY: SSE2 is an x86_64 baseline feature. All three loads address
        // eight initialized u16 lanes within this 24-lane array. No owners or
        // uninitialized padding are read. Alignment is not required by loadu.
        unsafe {
            let needle = _mm_set1_epi16(tag as i16);
            let base = tags.as_ptr();
            let a = _mm_movemask_epi8(_mm_cmpeq_epi16(_mm_loadu_si128(base.cast()), needle));
            let b = _mm_movemask_epi8(_mm_cmpeq_epi16(_mm_loadu_si128(base.add(8).cast()), needle));
            let c = _mm_movemask_epi8(_mm_cmpeq_epi16(
                _mm_loadu_si128(base.add(16).cast()),
                needle,
            ));
            a as u64 | ((b as u64) << 16) | ((c as u64) << 32)
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        tags.iter()
            .enumerate()
            .fold(0, |m, (i, &v)| m | if v == tag { 3 << (2 * i) } else { 0 })
    }
}

#[inline]
fn role(hash: u64) -> u8 {
    [3, 5, 6, 7][(hash >> 60) as usize & 3]
}

#[inline]
fn lane_role<const MODE: u8>(tag: u16) -> u8 {
    if MODE < 2 { ((tag >> 12) & 7) as u8 } else { 7 }
}

#[inline]
fn tag_for<const MODE: u8>(hash: u64, origin: usize) -> u16 {
    if MODE < 2 {
        PRESENT | ((role(hash) as u16) << 12) | (((hash >> 32) & 0xfff) as u16)
    } else {
        PRESENT | (((hash >> origin) & 0x7fff) as u16)
    }
}

impl<K, V> Tile<K, V> {
    fn new() -> Self {
        Self {
            header: Header {
                tags: [0; SLOTS],
                overflow: None,
                spill_len: 0,
            },
            owners: std::array::from_fn(|_| std::array::from_fn(|_| None)),
        }
    }
    #[inline]
    fn owner(&self, slot: usize) -> &Option<Box<Node<K, V>>> {
        &self.owners[slot / WIDTH][slot % WIDTH]
    }
    #[inline]
    fn owner_mut(&mut self, slot: usize) -> &mut Option<Box<Node<K, V>>> {
        &mut self.owners[slot / WIDTH][slot % WIDTH]
    }

    /// On failure the returned region mask is saturated and closed under all
    /// residual edges. This is an insertion obstruction, not a key-miss proof.
    fn plan<const MODE: u8, const COUNT: bool>(
        &self,
        allowed: u8,
        work: &mut Stats,
    ) -> Result<Plan, u8> {
        let free = matches(&self.header.tags, 0);
        // Unconstrained family is a strong control, with no artificial BFS.
        if MODE >= 2 {
            return if free != 0 {
                Ok(Plan {
                    empty: (free.trailing_zeros() / 2) as usize,
                    sources: [0; 2],
                    moves: 0,
                })
            } else {
                Err(7)
            };
        }
        let mut queue = [0; REGIONS];
        let mut tail = 0;
        let mut reached = allowed;
        let mut parent = [usize::MAX; REGIONS];
        for r in 0..REGIONS {
            if allowed & (1 << r) != 0 {
                let available = (free >> (16 * r)) & 0xffff;
                if available != 0 {
                    return Ok(Plan {
                        empty: r * WIDTH + (available.trailing_zeros() / 2) as usize,
                        sources: [0; 2],
                        moves: 0,
                    });
                }
                queue[tail] = r;
                tail += 1;
            }
        }
        let mut head = 0;
        while head < tail {
            let r = queue[head];
            head += 1;
            for slot in r * WIDTH..(r + 1) * WIDTH {
                let mut exits = if MODE == 1 {
                    if COUNT {
                        work.finder_native_hash_reads += 1;
                    }
                    role(self.owner(slot).as_ref().unwrap().hash)
                } else {
                    lane_role::<MODE>(self.header.tags[slot])
                } & !reached;
                while exits != 0 {
                    let dest = exits.trailing_zeros() as usize;
                    exits &= exits - 1;
                    reached |= 1 << dest;
                    parent[dest] = slot;
                    let available = (free >> (16 * dest)) & 0xffff;
                    if available != 0 {
                        let mut plan = Plan {
                            empty: dest * WIDTH + (available.trailing_zeros() / 2) as usize,
                            sources: [0; 2],
                            moves: 0,
                        };
                        let mut back = dest;
                        while parent[back] != usize::MAX {
                            plan.sources[plan.moves] = parent[back];
                            plan.moves += 1;
                            back = parent[back] / WIDTH;
                        }
                        return Ok(plan);
                    }
                    queue[tail] = dest;
                    tail += 1;
                }
            }
        }
        Err(reached)
    }

    fn execute<const COUNT: bool>(
        &mut self,
        plan: Plan,
        tag: u16,
        node: Box<Node<K, V>>,
        work: &mut Stats,
    ) {
        let mut hole = plan.empty;
        for &source in &plan.sources[..plan.moves] {
            let owner = self.owner_mut(source).take();
            *self.owner_mut(hole) = owner;
            self.header.tags[hole] = self.header.tags[source];
            self.header.tags[source] = 0;
            hole = source;
        }
        *self.owner_mut(hole) = Some(node);
        self.header.tags[hole] = tag;
        if COUNT {
            work.moved_owners += plan.moves as u64;
        }
    }

    fn place<const MODE: u8, const COUNT: bool>(
        &mut self,
        tag: u16,
        mut node: Box<Node<K, V>>,
        work: &mut Stats,
    ) {
        debug_assert!(node.next.is_none());
        match self.plan::<MODE, COUNT>(lane_role::<MODE>(tag), work) {
            Ok(plan) => self.execute::<COUNT>(plan, tag, node, work),
            Err(_) => {
                node.next = self.header.overflow.take();
                self.header.overflow = Some(node);
                self.header.spill_len += 1;
                if COUNT {
                    work.spill_insertions += 1;
                }
            }
        }
    }

    fn pop_spill(&mut self, index: usize) -> Box<Node<K, V>> {
        let mut link = &mut self.header.overflow;
        for _ in 0..index {
            link = &mut link.as_mut().unwrap().next;
        }
        let mut node = link.take().unwrap();
        *link = node.next.take();
        self.header.spill_len -= 1;
        node
    }

    fn promote<const MODE: u8, const COUNT: bool>(&mut self, origin: usize, work: &mut Stats) {
        let mut current = self.header.overflow.as_deref();
        let mut index = 0;
        while let Some(node) = current {
            if COUNT {
                work.spill_promote_scans += 1;
            }
            let tag = tag_for::<MODE>(node.hash, origin);
            if let Ok(plan) = self.plan::<MODE, COUNT>(lane_role::<MODE>(tag), work) {
                let node = self.pop_spill(index);
                self.execute::<COUNT>(plan, tag, node, work);
                return;
            }
            current = node.next.as_deref();
            index += 1;
        }
    }
}

impl<K: Eq, V> Tile<K, V> {
    #[inline]
    fn locate(&self, key: &K, hash: u64, tag: u16) -> Option<usize> {
        let mut mask = matches(&self.header.tags, tag);
        while mask != 0 {
            let slot = (mask.trailing_zeros() / 2) as usize;
            mask &= !(3u64 << (2 * slot));
            let node = self.owner(slot).as_ref().unwrap();
            if node.hash == hash && node.key == *key {
                return Some(slot);
            }
        }
        None
    }
    #[inline]
    fn get(&self, key: &K, hash: u64, tag: u16) -> Option<&V> {
        if let Some(slot) = self.locate(key, hash, tag) {
            return Some(&self.owner(slot).as_ref().unwrap().value);
        }
        let mut spill = self.header.overflow.as_deref();
        while let Some(node) = spill {
            if node.hash == hash && node.key == *key {
                return Some(&node.value);
            }
            spill = node.next.as_deref();
        }
        None
    }
    fn find_mut(&mut self, key: &K, hash: u64, tag: u16) -> Option<&mut V> {
        if let Some(slot) = self.locate(key, hash, tag) {
            return Some(&mut self.owner_mut(slot).as_mut().unwrap().value);
        }
        let mut spill = self.header.overflow.as_deref_mut();
        while let Some(node) = spill {
            if node.hash == hash && node.key == *key {
                return Some(&mut node.value);
            }
            spill = node.next.as_deref_mut();
        }
        None
    }
}

pub struct ProjectionMap<K, V, S = FastBuild, const MODE: u8 = 0, const COUNT: bool = false> {
    tiles: Vec<Tile<K, V>>,
    len: usize,
    hasher: S,
    origin: usize,
    work: Stats,
}

impl<K, V, S, const MODE: u8, const COUNT: bool> ProjectionMap<K, V, S, MODE, COUNT> {
    pub fn with_capacity_and_hasher(capacity: usize, hasher: S) -> Self {
        assert!(MODE < 4);
        let count = Self::tiles_for(capacity);
        Self {
            tiles: (0..count).map(|_| Tile::new()).collect(),
            len: 0,
            hasher,
            origin: count.trailing_zeros() as usize,
            work: Stats::default(),
        }
    }
    fn tiles_for(capacity: usize) -> usize {
        capacity
            .div_ceil(TARGET)
            .max(1)
            .checked_next_power_of_two()
            .expect("capacity overflow")
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn capacity(&self) -> usize {
        self.tiles.len() * TARGET
    }
    pub fn stats(&self) -> Stats {
        self.work
    }
    pub fn footprint(&self) -> Footprint {
        let overflow = self.tiles.iter().map(|t| t.header.spill_len).sum::<usize>();
        Footprint {
            directory_bytes: self.tiles.capacity() * size_of::<Tile<K, V>>(),
            node_bytes: self.len * size_of::<Node<K, V>>(),
            main_records: self.len - overflow,
            overflow_records: overflow,
            tiles: self.tiles.len(),
            tag_bits_remaining: if MODE < 2 {
                12
            } else {
                15 - (self.tiles.len().trailing_zeros() as usize).saturating_sub(self.origin)
            },
        }
    }
    pub fn reserve(&mut self, additional: usize) {
        let count = Self::tiles_for(self.len.checked_add(additional).expect("capacity overflow"));
        if count > self.tiles.len() {
            self.rebuild(count, false);
        }
    }
    pub fn shrink_to_fit(&mut self) {
        let count = Self::tiles_for(self.len);
        if count < self.tiles.len() {
            self.rebuild(count, false);
        }
    }
    /// Explicitly paid projection refinement; no native payload/key is moved.
    pub fn refresh_projection(&mut self) {
        if MODE >= 2 {
            self.rebuild(self.tiles.len(), true);
        }
    }
    fn rebuild(&mut self, count: usize, force_refresh: bool) {
        let old_bits = self.tiles.len().trailing_zeros() as usize;
        let new_bits = count.trailing_zeros() as usize;
        let projected =
            MODE == 3 && !force_refresh && new_bits >= old_bits && new_bits <= self.origin + 15;
        let origin = if MODE == 3
            && !force_refresh
            && new_bits >= self.origin
            && new_bits <= self.origin + 15
        {
            self.origin
        } else {
            new_bits
        };
        let new: Vec<_> = (0..count).map(|_| Tile::new()).collect();
        let old = replace(&mut self.tiles, new);
        for (old_index, mut tile) in old.into_iter().enumerate() {
            for slot in 0..SLOTS {
                if let Some(node) = tile.owner_mut(slot).take() {
                    let (dest, tag) = if projected {
                        let extra = ((tile.header.tags[slot] & 0x7fff) as usize
                            >> (old_bits - self.origin))
                            & ((count - 1) >> old_bits);
                        if COUNT {
                            self.work.migration_projected_routes += 1;
                        }
                        (old_index | (extra << old_bits), tile.header.tags[slot])
                    } else {
                        if COUNT {
                            self.work.migration_native_hash_reads += 1;
                        }
                        (
                            node.hash as usize & (count - 1),
                            tag_for::<MODE>(node.hash, origin),
                        )
                    };
                    self.tiles[dest].place::<MODE, COUNT>(tag, node, &mut self.work);
                }
            }
            while let Some(mut node) = tile.header.overflow.take() {
                tile.header.overflow = node.next.take();
                if COUNT {
                    self.work.migration_native_hash_reads += 1;
                }
                let dest = node.hash as usize & (count - 1);
                let tag = tag_for::<MODE>(node.hash, origin);
                self.tiles[dest].place::<MODE, COUNT>(tag, node, &mut self.work);
            }
        }
        self.origin = origin;
        if COUNT {
            self.work.rebuilds += 1;
        }
    }

    /// Expensive semantic audit, never inside timed loops.
    pub fn check(&self) {
        assert_eq!(size_of::<Header<K, V>>(), 64);
        assert_eq!(size_of::<Tile<K, V>>(), 256);
        let mut records = 0;
        for (index, tile) in self.tiles.iter().enumerate() {
            for slot in 0..SLOTS {
                let tag = tile.header.tags[slot];
                match tile.owner(slot) {
                    Some(node) => {
                        assert_ne!(tag, 0);
                        assert!(node.next.is_none());
                        assert_eq!(node.hash as usize & (self.tiles.len() - 1), index);
                        assert_eq!(tag, tag_for::<MODE>(node.hash, self.origin));
                        assert_ne!(lane_role::<MODE>(tag) & (1 << (slot / WIDTH)), 0);
                        records += 1;
                    }
                    None => assert_eq!(tag, 0),
                }
            }
            let mut spill = tile.header.overflow.as_deref();
            let mut count = 0;
            while let Some(node) = spill {
                assert_eq!(node.hash as usize & (self.tiles.len() - 1), index);
                let allowed = lane_role::<MODE>(tag_for::<MODE>(node.hash, self.origin));
                assert!(
                    tile.plan::<MODE, false>(allowed, &mut Stats::default())
                        .is_err(),
                    "main matching not maximum"
                );
                count += 1;
                spill = node.next.as_deref();
            }
            assert_eq!(count, tile.header.spill_len);
            records += count;
        }
        assert_eq!(records, self.len);
    }
}

impl<K: std::hash::Hash + Eq, V, S: BuildHasher, const MODE: u8, const COUNT: bool>
    ProjectionMap<K, V, S, MODE, COUNT>
{
    #[inline]
    pub fn get(&self, key: &K) -> Option<&V> {
        let hash = self.hasher.hash_one(key);
        let tile = &self.tiles[hash as usize & (self.tiles.len() - 1)];
        tile.get(key, hash, tag_for::<MODE>(hash, self.origin))
    }
    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        let hash = self.hasher.hash_one(&key);
        let index = hash as usize & (self.tiles.len() - 1);
        if let Some(old) =
            self.tiles[index].find_mut(&key, hash, tag_for::<MODE>(hash, self.origin))
        {
            return Some(replace(old, value));
        }
        let node = Box::new(Node {
            hash,
            key,
            value,
            next: None,
        });
        self.reserve(1);
        let index = hash as usize & (self.tiles.len() - 1);
        let tag = tag_for::<MODE>(hash, self.origin);
        self.tiles[index].place::<MODE, COUNT>(tag, node, &mut self.work);
        self.len += 1;
        None
    }
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let hash = self.hasher.hash_one(key);
        let index = hash as usize & (self.tiles.len() - 1);
        let tile = &mut self.tiles[index];
        let tag = tag_for::<MODE>(hash, self.origin);
        if let Some(slot) = tile.locate(key, hash, tag) {
            let node = tile.owner_mut(slot).take().unwrap();
            tile.header.tags[slot] = 0;
            tile.promote::<MODE, COUNT>(self.origin, &mut self.work);
            self.len -= 1;
            return Some(node.value);
        }
        let mut position = 0;
        let mut spill = tile.header.overflow.as_deref();
        while let Some(node) = spill {
            if node.hash == hash && node.key == *key {
                let node = tile.pop_spill(position);
                self.len -= 1;
                return Some(node.value);
            }
            position += 1;
            spill = node.next.as_deref();
        }
        None
    }
}

impl<K, V, S, const MODE: u8, const COUNT: bool> Drop for ProjectionMap<K, V, S, MODE, COUNT> {
    fn drop(&mut self) {
        // A constant full hash may produce an arbitrarily long spill list.
        // Iterative detachment avoids recursive Box-chain destruction.
        for tile in &mut self.tiles {
            while let Some(mut node) = tile.header.overflow.take() {
                tile.header.overflow = node.next.take();
            }
        }
    }
}

#[cfg(test)]
mod tests;
