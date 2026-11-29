//! Sequential research fixture, not a production concurrent dictionary.
//! Modes: 0 = joint eligibility projection, 1 = same family with native finder,
//! 2 = unconstrained 15-bit projection refreshed on resize, 3 = unconstrained
//! future-route window retained across resize until its information is exhausted.
//! 4 = one future route bit in owner-pointer permutation plus 15 explicit bits,
//! 5 = the same retained window with a paid explicit per-slot future bit.
//! 6 = MODE4's exact pointer-family transitions with a compiled controller.
//! Full-key equality is mandatory after every candidate match.

mod pointer_orbit;
mod pointer_orbit_compiled;

/// Global immutable compiled-controller data, additional to every map's heap.
pub const POINTER_COMPILED_TABLE_BYTES: usize = pointer_orbit_compiled::TABLE_BYTES;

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
    /// Transfers of already resident main owners; excludes requested placement,
    /// requested removal and the promoted overflow owner's own placement.
    pub moved_owners: u64,
    pub finder_native_hash_reads: u64,
    pub migration_native_hash_reads: u64,
    pub migration_projected_routes: u64,
    pub spill_promote_scans: u64,
    pub spill_insertions: u64,
    pub spill_promotions: u64,
    pub rebuilds: u64,
    /// Logical quartet home decodes, including one inside each orbit planner.
    pub pointer_decodes: u64,
    /// Applied source-to-vacancy owner transfers in the pointer family.
    pub pointer_moves: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct QueryCost {
    pub main_candidates: u64,
    pub spill_candidates: u64,
    pub found: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Footprint {
    pub directory_bytes: usize,
    pub node_bytes: usize,
    pub main_records: usize,
    pub overflow_records: usize,
    pub tiles: usize,
    pub tag_bits_remaining: usize,
    /// Extra routing bit, not an extra bit in the query's explicit tag filter.
    pub hidden_active: bool,
}

#[repr(C, align(64))]
struct Header<K, V> {
    tags: [u16; SLOTS],
    overflow: Option<Box<Node<K, V>>>,
    /// MODE5 uses its low 24 bits. MODE4 and the other modes leave it zero.
    /// This replaces the old spill count; diagnostics count the list directly.
    hidden_bits: usize,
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
                hidden_bits: 0,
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

    fn addresses(&self, first: usize) -> [usize; 4] {
        std::array::from_fn(|i| {
            self.owner(first + i)
                .as_ref()
                .map_or(0, |node| (node.as_ref() as *const Node<K, V>).addr())
        })
    }

    fn orbit_moves<const COUNT: bool>(
        &mut self,
        first: usize,
        plan: pointer_orbit::Plan,
        work: &mut Stats,
    ) {
        for &(source, destination) in &plan.moves[..plan.move_count] {
            let source = first + source;
            let destination = first + destination;
            debug_assert!(self.owner(destination).is_none());
            let owner = self.owner_mut(source).take();
            *self.owner_mut(destination) = owner;
            self.header.tags[destination] = self.header.tags[source];
            self.header.tags[source] = 0;
        }
        if COUNT {
            work.moved_owners += plan.move_count as u64;
            work.pointer_moves += plan.move_count as u64;
        }
    }

    fn insert_future<const MODE: u8, const COUNT: bool>(
        &mut self,
        tag: u16,
        node: Box<Node<K, V>>,
        home: u8,
        work: &mut Stats,
    ) -> Result<(), Box<Node<K, V>>> {
        let free = matches(&self.header.tags, 0);
        if free == 0 {
            return Err(node);
        }
        let available = (free.trailing_zeros() / 2) as usize;
        let slot = if MODE == 4 || MODE == 6 {
            let first = available & !3;
            let address = (node.as_ref() as *const Node<K, V>).addr();
            let addresses = self.addresses(first);
            let plan = if MODE == 6 {
                pointer_orbit_compiled::insert(addresses, address, home)
            } else {
                pointer_orbit::insert(addresses, address, home)
            };
            if COUNT {
                work.pointer_decodes += 1;
            }
            self.orbit_moves::<COUNT>(first, plan, work);
            first + plan.insertion_slot.unwrap()
        } else {
            self.header.hidden_bits =
                (self.header.hidden_bits & !(1 << available)) | (usize::from(home) << available);
            available
        };
        *self.owner_mut(slot) = Some(node);
        self.header.tags[slot] = tag;
        Ok(())
    }

    fn remove_main<const MODE: u8, const COUNT: bool>(
        &mut self,
        slot: usize,
        active: bool,
        work: &mut Stats,
    ) -> Box<Node<K, V>> {
        let plan = if (MODE == 4 || MODE == 6) && active {
            let first = slot & !3;
            let addresses = self.addresses(first);
            let plan = if MODE == 6 {
                pointer_orbit_compiled::remove(addresses, slot % 4)
            } else {
                pointer_orbit::remove(addresses, slot % 4)
            };
            if COUNT {
                work.pointer_decodes += 1;
            }
            Some((first, plan))
        } else {
            None
        };
        let node = self.owner_mut(slot).take().unwrap();
        self.header.tags[slot] = 0;
        if let Some((first, plan)) = plan {
            self.orbit_moves::<COUNT>(first, plan, work);
        }
        if MODE == 5 && active {
            self.header.hidden_bits &= !(1 << slot);
        }
        node
    }

    fn future_homes<const MODE: u8, const COUNT: bool>(&self, work: &mut Stats) -> usize {
        if MODE == 5 {
            return self.header.hidden_bits;
        }
        let mut bits = 0;
        for first in (0..SLOTS).step_by(4) {
            if self.header.tags[first..first + 4]
                .iter()
                .all(|&tag| tag == 0)
            {
                continue;
            }
            let addresses = self.addresses(first);
            let homes = if MODE == 6 {
                pointer_orbit_compiled::homes(addresses)
            } else {
                pointer_orbit::homes(addresses)
            };
            bits |= usize::from(homes) << first;
            if COUNT {
                work.pointer_decodes += 1;
            }
        }
        bits
    }

    fn spill_count(&self) -> usize {
        let mut count = 0;
        let mut node = self.header.overflow.as_deref();
        while let Some(current) = node {
            count += 1;
            node = current.next.as_deref();
        }
        count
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
        node: Box<Node<K, V>>,
        home: u8,
        active: bool,
        work: &mut Stats,
    ) {
        debug_assert!(node.next.is_none());
        let mut node = if MODE >= 4 && active {
            match self.insert_future::<MODE, COUNT>(tag, node, home, work) {
                Ok(()) => return,
                Err(node) => node,
            }
        } else {
            match self.plan::<MODE, COUNT>(lane_role::<MODE>(tag), work) {
                Ok(plan) => {
                    self.execute::<COUNT>(plan, tag, node, work);
                    return;
                }
                Err(_) => node,
            }
        };
        node.next = self.header.overflow.take();
        self.header.overflow = Some(node);
        if COUNT {
            work.spill_insertions += 1;
        }
    }

    fn pop_spill(&mut self, index: usize) -> Box<Node<K, V>> {
        let mut link = &mut self.header.overflow;
        for _ in 0..index {
            link = &mut link.as_mut().unwrap().next;
        }
        let mut node = link.take().unwrap();
        *link = node.next.take();
        node
    }

    fn promote<const MODE: u8, const COUNT: bool>(
        &mut self,
        origin: usize,
        active: bool,
        work: &mut Stats,
    ) {
        if MODE >= 4 && active {
            if let Some(node) = self.header.overflow.as_deref() {
                if COUNT {
                    work.spill_promote_scans += 1;
                }
                let hash = node.hash;
                let tag = tag_for::<MODE>(hash, origin);
                let home = ((hash >> (origin - 1)) & 1) as u8;
                let node = self.pop_spill(0);
                self.place::<MODE, COUNT>(tag, node, home, true, work);
                if COUNT {
                    work.spill_promotions += 1;
                }
            }
            return;
        }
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
                if COUNT {
                    work.spill_promotions += 1;
                }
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
    hidden_active: bool,
    work: Stats,
}

impl<K, V, S, const MODE: u8, const COUNT: bool> ProjectionMap<K, V, S, MODE, COUNT> {
    pub fn with_capacity_and_hasher(capacity: usize, hasher: S) -> Self {
        assert!(MODE < 7);
        let count = Self::tiles_for(capacity);
        Self {
            tiles: (0..count).map(|_| Tile::new()).collect(),
            len: 0,
            hasher,
            origin: count.trailing_zeros() as usize + usize::from(MODE >= 4),
            hidden_active: MODE >= 4,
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
        let overflow = self.tiles.iter().map(Tile::spill_count).sum::<usize>();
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
            hidden_active: self.hidden_active,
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
        let projected = if MODE >= 4 {
            !force_refresh && new_bits > old_bits && new_bits <= self.origin + 15
        } else {
            MODE == 3 && !force_refresh && new_bits >= old_bits && new_bits <= self.origin + 15
        };
        let active = MODE >= 4 && !projected;
        let origin = if MODE >= 4 {
            if projected { self.origin } else { new_bits + 1 }
        } else if MODE == 3
            && !force_refresh
            && new_bits >= self.origin
            && new_bits <= self.origin + 15
        {
            self.origin
        } else {
            new_bits
        };
        let new: Vec<_> = (0..count).map(|_| Tile::new()).collect();
        let mut old = replace(&mut self.tiles, new);
        for (old_index, tile) in old.iter_mut().enumerate() {
            // Decode a complete old quartet before draining any of its owners.
            // The addresses are borrowed from live Boxes and never reconstructed.
            let hidden = if MODE >= 4 && projected && self.hidden_active {
                tile.future_homes::<MODE, COUNT>(&mut self.work)
            } else {
                0
            };
            for slot in 0..SLOTS {
                if let Some(node) = tile.owner_mut(slot).take() {
                    let (dest, tag, home) = if projected {
                        let tag = tile.header.tags[slot];
                        let dest = if MODE >= 4 && self.hidden_active {
                            debug_assert_eq!(old_bits + 1, self.origin);
                            let first_bit = ((hidden >> slot) & 1) << old_bits;
                            let extra = ((tag & 0x7fff) as usize & ((count - 1) >> self.origin))
                                << self.origin;
                            old_index | first_bit | extra
                        } else {
                            let extra = ((tag & 0x7fff) as usize >> (old_bits - self.origin))
                                & ((count - 1) >> old_bits);
                            old_index | (extra << old_bits)
                        };
                        if COUNT {
                            self.work.migration_projected_routes += 1;
                        }
                        (dest, tag, 0)
                    } else {
                        let hash = node.hash;
                        if COUNT {
                            self.work.migration_native_hash_reads += 1;
                        }
                        let home = if active {
                            ((hash >> (origin - 1)) & 1) as u8
                        } else {
                            0
                        };
                        (
                            hash as usize & (count - 1),
                            tag_for::<MODE>(hash, origin),
                            home,
                        )
                    };
                    self.tiles[dest].place::<MODE, COUNT>(tag, node, home, active, &mut self.work);
                }
            }
            while let Some(mut node) = tile.header.overflow.take() {
                tile.header.overflow = node.next.take();
                let hash = node.hash;
                if COUNT {
                    self.work.migration_native_hash_reads += 1;
                }
                let dest = hash as usize & (count - 1);
                let tag = tag_for::<MODE>(hash, origin);
                let home = if active {
                    ((hash >> (origin - 1)) & 1) as u8
                } else {
                    0
                };
                self.tiles[dest].place::<MODE, COUNT>(tag, node, home, active, &mut self.work);
            }
        }
        self.origin = origin;
        self.hidden_active = active;
        if COUNT {
            self.work.rebuilds += 1;
        }
    }

    /// Expensive semantic audit, never inside timed loops.
    pub fn check(&self) {
        assert_eq!(size_of::<Header<K, V>>(), 64);
        assert_eq!(size_of::<Tile<K, V>>(), 256);
        if self.hidden_active {
            assert!(MODE >= 4);
            assert_eq!(self.origin, self.tiles.len().trailing_zeros() as usize + 1);
        } else if MODE >= 4 {
            assert!(self.origin <= self.tiles.len().trailing_zeros() as usize);
        }
        let mut records = 0;
        for (index, tile) in self.tiles.iter().enumerate() {
            let hidden = if self.hidden_active {
                tile.future_homes::<MODE, false>(&mut Stats::default())
            } else {
                0
            };
            if MODE != 5 || !self.hidden_active {
                assert_eq!(tile.header.hidden_bits, 0);
            }
            assert_eq!(tile.header.hidden_bits >> SLOTS, 0);
            for slot in 0..SLOTS {
                let tag = tile.header.tags[slot];
                match tile.owner(slot) {
                    Some(node) => {
                        assert_ne!(tag, 0);
                        assert!(node.next.is_none());
                        assert_eq!(node.hash as usize & (self.tiles.len() - 1), index);
                        assert_eq!(tag, tag_for::<MODE>(node.hash, self.origin));
                        assert_ne!(lane_role::<MODE>(tag) & (1 << (slot / WIDTH)), 0);
                        if self.hidden_active {
                            assert_eq!(
                                (hidden >> slot) & 1,
                                (node.hash >> (self.origin - 1)) as usize & 1
                            );
                        }
                        records += 1;
                    }
                    None => {
                        assert_eq!(tag, 0);
                        assert_eq!((hidden >> slot) & 1, 0);
                    }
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
    /// Separate diagnostic traversal. The ordinary lookup has no census
    /// counters or shared writes; this follows its exact early-success path.
    pub fn probe_cost(&self, key: &K) -> QueryCost {
        let hash = self.hasher.hash_one(key);
        let tile = &self.tiles[hash as usize & (self.tiles.len() - 1)];
        let mut mask = matches(&tile.header.tags, tag_for::<MODE>(hash, self.origin));
        let mut cost = QueryCost::default();
        while mask != 0 {
            let slot = (mask.trailing_zeros() / 2) as usize;
            mask &= !(3_u64 << (2 * slot));
            let node = tile.owner(slot).as_ref().unwrap();
            cost.main_candidates += 1;
            if node.hash == hash && node.key == *key {
                cost.found = true;
                return cost;
            }
        }
        let mut spill = tile.header.overflow.as_deref();
        while let Some(node) = spill {
            cost.spill_candidates += 1;
            if node.hash == hash && node.key == *key {
                cost.found = true;
                return cost;
            }
            spill = node.next.as_deref();
        }
        cost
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
        let home = if self.hidden_active {
            ((hash >> (self.origin - 1)) & 1) as u8
        } else {
            0
        };
        self.tiles[index].place::<MODE, COUNT>(tag, node, home, self.hidden_active, &mut self.work);
        self.len += 1;
        None
    }
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let hash = self.hasher.hash_one(key);
        let index = hash as usize & (self.tiles.len() - 1);
        let tile = &mut self.tiles[index];
        let tag = tag_for::<MODE>(hash, self.origin);
        if let Some(slot) = tile.locate(key, hash, tag) {
            let node = tile.remove_main::<MODE, COUNT>(slot, self.hidden_active, &mut self.work);
            tile.promote::<MODE, COUNT>(self.origin, self.hidden_active, &mut self.work);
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
