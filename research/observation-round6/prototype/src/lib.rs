//! Sequential exact native dictionary experiment. Not a concurrent container.
//! MODE 0: real allocation-address color supplies four future routing bits.
//! MODE 1: identical colored allocation, explicit bits in the same header.
//! MODE 2: identical colored allocation, cached native hash routes every split.
//! MODE 3: unconstrained allocation from the same slabs, cached-hash routing.
//! Colors are not generations. All operations preserve ordinary Rust borrowing.

use std::alloc::{Layout, alloc, dealloc, handle_alloc_error};
use std::hash::{BuildHasher, Hash, Hasher};
use std::mem::{align_of, replace, size_of};
use std::ptr::NonNull;

pub const SLOTS: usize = 16;
pub const TARGET: usize = 12;
pub const COLORS: usize = 16;
const PER_COLOR: usize = 32;
const SLAB_SLOTS: usize = COLORS * PER_COLOR;

#[derive(Clone, Default)]
pub struct FastBuild;
pub struct FastHasher(u64);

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

/// `next` is non-owning; ownership belongs exactly once to a tile or spill list.
#[repr(C)]
pub struct Node<K, V> {
    pub hash: u64,
    pub key: K,
    pub value: V,
    next: Option<NonNull<Node<K, V>>>,
}

/// Typed nodes are initialized only in occupied slots. Vacant slots hold one
/// raw next-free pointer instead. Whole slabs are the only allocations freed.
struct Arena<K, V> {
    slabs: Vec<NonNull<u8>>,
    free: [Option<NonNull<Node<K, V>>>; COLORS],
    stride: usize,
    stride_shift: u32,
    layout: Layout,
}
impl<K, V> Arena<K, V> {
    fn new() -> Self {
        let stride = size_of::<Node<K, V>>()
            .max(align_of::<Node<K, V>>())
            .next_power_of_two();
        let bytes = stride.checked_mul(SLAB_SLOTS).expect("slab size overflow");
        let alignment = stride.checked_mul(COLORS).expect("slab alignment overflow");
        Self {
            slabs: Vec::new(),
            free: [None; COLORS],
            stride,
            stride_shift: stride.trailing_zeros(),
            layout: Layout::from_size_align(bytes, alignment).expect("invalid slab layout"),
        }
    }
    #[inline]
    fn color(&self, node: NonNull<Node<K, V>>) -> usize {
        (node.as_ptr().addr() >> self.stride_shift) & (COLORS - 1)
    }
    fn add_slab<const COLORED: bool>(&mut self) {
        // Reserve bookkeeping before obtaining raw allocation ownership.
        self.slabs.reserve(1);
        // SAFETY: layout is nonzero and valid; allocation is checked below.
        let allocation = unsafe { alloc(self.layout) };
        let base = NonNull::new(allocation).unwrap_or_else(|| handle_alloc_error(self.layout));
        self.slabs.push(base);
        for i in 0..SLAB_SLOTS {
            // SAFETY: each slot is within this allocation, aligned for Node
            // and for its free-list pointer, and contains no live Node yet.
            let slot = unsafe { NonNull::new_unchecked(base.as_ptr().add(i * self.stride).cast()) };
            let color = if COLORED { self.color(slot) } else { 0 };
            unsafe {
                slot.as_ptr()
                    .cast::<Option<NonNull<Node<K, V>>>>()
                    .write(self.free[color]);
            }
            self.free[color] = Some(slot);
        }
    }
    fn insert<const COLORED: bool>(
        &mut self,
        requested: usize,
        node: Node<K, V>,
    ) -> NonNull<Node<K, V>> {
        let color = if COLORED {
            if self.free[requested].is_none() {
                self.add_slab::<true>();
            }
            requested
        } else {
            // The ordinary allocator needs no color policy or free-list scan.
            if self.free[0].is_none() {
                self.add_slab::<false>();
            }
            0
        };
        let slot = self.free[color].expect("fresh slab has each color");
        // SAFETY: this slot is vacant and contains its initialized free link.
        // After removing it from the free list, write initializes one Node.
        unsafe {
            self.free[color] = slot.as_ptr().cast::<Option<NonNull<Node<K, V>>>>().read();
            slot.as_ptr().write(node);
        }
        slot
    }
    /// Caller has removed the unique directory ownership before this call.
    unsafe fn remove<const COLORED: bool>(&mut self, slot: NonNull<Node<K, V>>) -> Node<K, V> {
        let color = if COLORED { self.color(slot) } else { 0 };
        // SAFETY: caller supplies a live uniquely owned slot. read transfers
        // all K/V ownership out before its storage becomes a free-list link.
        let node = unsafe { slot.as_ptr().read() };
        unsafe {
            slot.as_ptr()
                .cast::<Option<NonNull<Node<K, V>>>>()
                .write(self.free[color]);
        }
        self.free[color] = Some(slot);
        node
    }
}
impl<K, V> Drop for Arena<K, V> {
    fn drop(&mut self) {
        for base in &self.slabs {
            // SAFETY: Map drops live nodes before its arena fields drop.
            // Each slab was allocated with this exact layout exactly once.
            unsafe {
                dealloc(base.as_ptr(), self.layout);
            }
        }
    }
}

#[repr(C, align(64))]
struct Header<K, V> {
    tags: [u16; SLOTS],
    routes: u64,
    spill: Option<NonNull<Node<K, V>>>,
}
#[repr(C, align(64))]
struct Tile<K, V> {
    header: Header<K, V>,
    owners: [Option<NonNull<Node<K, V>>>; SLOTS],
}
impl<K, V> Tile<K, V> {
    fn new() -> Self {
        Self {
            header: Header {
                tags: [0; SLOTS],
                routes: 0,
                spill: None,
            },
            owners: [None; SLOTS],
        }
    }
}

#[inline]
fn matches(tags: &[u16; SLOTS], tag: u16) -> u32 {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::{
            _mm_cmpeq_epi16, _mm_loadu_si128, _mm_movemask_epi8, _mm_set1_epi16,
        };
        // SAFETY: SSE2 is baseline x86_64; both reads stay within tags. No
        // pointers, uninitialized padding or concurrently modified bytes read.
        unsafe {
            let needle = _mm_set1_epi16(tag as i16);
            let p = tags.as_ptr();
            let a = _mm_movemask_epi8(_mm_cmpeq_epi16(_mm_loadu_si128(p.cast()), needle));
            let b = _mm_movemask_epi8(_mm_cmpeq_epi16(_mm_loadu_si128(p.add(8).cast()), needle));
            (a as u32) | ((b as u32) << 16)
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        tags.iter()
            .enumerate()
            .fold(0, |m, (i, &t)| m | if t == tag { 3 << (2 * i) } else { 0 })
    }
}
#[inline]
fn tag(hash: u64) -> u16 {
    0x8000 | ((hash >> 49) as u16)
}
fn tile_count(capacity: usize) -> usize {
    capacity.div_ceil(TARGET).max(1).next_power_of_two()
}
fn new_tiles<K, V>(n: usize) -> Vec<Tile<K, V>> {
    (0..n).map(|_| Tile::new()).collect()
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub projected_routes: u64,
    pub native_hash_routes: u64,
    pub source_index_routes: u64,
    /// Spill promotions on deletion; excludes ordinary rebuild owner traffic.
    pub survivor_moves: u64,
    pub rebuilds: u64,
    pub spill_insertions: u64,
}
#[derive(Clone, Debug)]
pub struct Footprint {
    pub directory_bytes: usize,
    pub arena_bytes: usize,
    pub live_nodes: usize,
    pub tile_count: usize,
    pub slab_count: usize,
    pub stride: usize,
    pub color_counts: [usize; COLORS],
    pub main_nodes: usize,
    pub spill_nodes: usize,
    pub origin_bits: u32,
    pub current_bits: u32,
}

pub struct Map<K, V, S, const MODE: u8, const COUNT: bool = false> {
    tiles: Vec<Tile<K, V>>,
    arena: Arena<K, V>,
    hasher: S,
    len: usize,
    origin: u32,
    stats: Stats,
}
impl<K: Hash + Eq, V, S: BuildHasher, const MODE: u8, const COUNT: bool> Map<K, V, S, MODE, COUNT> {
    pub fn with_capacity_and_hasher(capacity: usize, hasher: S) -> Self {
        assert!(MODE < 4);
        let n = tile_count(capacity);
        assert!(n.trailing_zeros() <= 49, "route overlaps filter bits");
        Self {
            tiles: new_tiles(n),
            arena: Arena::new(),
            hasher,
            len: 0,
            origin: n.trailing_zeros(),
            stats: Stats::default(),
        }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn stats(&self) -> Stats {
        self.stats
    }
    fn find(&self, key: &K, hash: u64) -> Option<NonNull<Node<K, V>>> {
        let tile = &self.tiles[hash as usize & (self.tiles.len() - 1)];
        let mut mask = matches(&tile.header.tags, tag(hash));
        while mask != 0 {
            let slot = (mask.trailing_zeros() / 2) as usize;
            mask &= !(3 << (2 * slot));
            let p = tile.owners[slot].expect("tag/owner invariant");
            // SAFETY: every occupied owner is live for the &self lifetime;
            // updates require exclusive &mut self, so no concurrent freeing.
            let node = unsafe { p.as_ref() };
            if node.hash == hash && node.key == *key {
                return Some(p);
            }
        }
        let mut p = tile.header.spill;
        while let Some(current) = p {
            let node = unsafe { current.as_ref() };
            if node.hash == hash && node.key == *key {
                return Some(current);
            }
            p = node.next;
        }
        None
    }
    pub fn get(&self, key: &K) -> Option<&V> {
        let hash = self.hasher.hash_one(key);
        let p = self.find(key, hash)?;
        // SAFETY: find returns a live native node protected by this borrow.
        Some(unsafe { &p.as_ref().value })
    }
    /// Exactly one pointer owner is installed; no user code is called here.
    fn place(&mut self, index: usize, mut p: NonNull<Node<K, V>>, tag: u16, color: usize) {
        let tile = &mut self.tiles[index];
        let free = matches(&tile.header.tags, 0);
        if free != 0 {
            let slot = (free.trailing_zeros() / 2) as usize;
            tile.owners[slot] = Some(p);
            tile.header.tags[slot] = tag;
            if MODE == 1 {
                let shift = 4 * slot;
                tile.header.routes =
                    (tile.header.routes & !(15u64 << shift)) | ((color as u64) << shift);
            }
        } else {
            // SAFETY: exclusive operation, p is live and currently unlinked.
            unsafe {
                p.as_mut().next = tile.header.spill;
            }
            tile.header.spill = Some(p);
            if COUNT {
                self.stats.spill_insertions += 1;
            }
        }
    }
    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        let hash = self.hasher.hash_one(&key);
        if let Some(mut p) = self.find(&key, hash) {
            // SAFETY: exclusive borrow; replacement preserves the field's
            // native address and keeps the original canonical key.
            return Some(unsafe { replace(&mut p.as_mut().value, value) });
        }
        self.reserve(self.len.checked_add(1).expect("size overflow"));
        let color = ((hash >> self.origin) & 15) as usize;
        let node = Node {
            hash,
            key,
            value,
            next: None,
        };
        let p = if MODE == 3 {
            self.arena.insert::<false>(color, node)
        } else {
            self.arena.insert::<true>(color, node)
        };
        let index = hash as usize & (self.tiles.len() - 1);
        self.place(index, p, tag(hash), color);
        self.len += 1;
        None
    }
    pub fn remove(&mut self, key: &K) -> Option<(K, V)> {
        let hash = self.hasher.hash_one(key);
        let index = hash as usize & (self.tiles.len() - 1);
        let tile = &mut self.tiles[index];
        let mut mask = matches(&tile.header.tags, tag(hash));
        while mask != 0 {
            let slot = (mask.trailing_zeros() / 2) as usize;
            mask &= !(3 << (2 * slot));
            let p = tile.owners[slot].expect("tag/owner invariant");
            let node = unsafe { p.as_ref() };
            if node.hash != hash || node.key != *key {
                continue;
            }
            tile.owners[slot] = None;
            tile.header.tags[slot] = 0;
            if MODE == 1 {
                tile.header.routes &= !(15u64 << (4 * slot));
            }
            if let Some(mut promoted) = tile.header.spill {
                let promoted_node = unsafe { promoted.as_mut() };
                tile.header.spill = promoted_node.next.take();
                tile.owners[slot] = Some(promoted);
                tile.header.tags[slot] = tag(promoted_node.hash);
                if MODE == 1 {
                    tile.header.routes |= ((promoted_node.hash >> self.origin) & 15) << (4 * slot);
                }
                if COUNT {
                    self.stats.survivor_moves += 1;
                }
            }
            // SAFETY: p has just lost its only directory/spill owner.
            let Node { key, value, .. } = if MODE == 3 {
                unsafe { self.arena.remove::<false>(p) }
            } else {
                unsafe { self.arena.remove::<true>(p) }
            };
            self.len -= 1;
            return Some((key, value));
        }
        let mut previous: Option<NonNull<Node<K, V>>> = None;
        let mut cursor = tile.header.spill;
        while let Some(p) = cursor {
            let node = unsafe { p.as_ref() };
            if node.hash == hash && node.key == *key {
                if let Some(mut prior) = previous {
                    unsafe {
                        prior.as_mut().next = node.next;
                    }
                } else {
                    tile.header.spill = node.next;
                }
                let Node { key, value, .. } = if MODE == 3 {
                    unsafe { self.arena.remove::<false>(p) }
                } else {
                    unsafe { self.arena.remove::<true>(p) }
                };
                self.len -= 1;
                return Some((key, value));
            }
            previous = Some(p);
            cursor = node.next;
        }
        None
    }
    /// Total intended capacity, not additional entries.
    pub fn reserve(&mut self, capacity: usize) {
        let n = tile_count(capacity.max(self.len));
        if n > self.tiles.len() {
            self.rebuild(n);
        }
    }
    /// Shrinks the directory. Stable native slabs deliberately retain their
    /// allocation high-water mark; footprint() exposes this retained memory.
    pub fn shrink_to_fit(&mut self) {
        let n = tile_count(self.len);
        if n < self.tiles.len() {
            self.rebuild(n);
        }
    }
    fn rebuild(&mut self, n: usize) {
        let new_bits = n.trailing_zeros();
        assert!(new_bits <= 49, "route overlaps filter bits");
        let old_bits = self.tiles.len().trailing_zeros();
        let projected = (MODE == 0 || MODE == 1)
            && new_bits > old_bits
            && old_bits >= self.origin
            && new_bits <= self.origin + 4;
        let mut old = replace(&mut self.tiles, new_tiles(n));
        // Drain in place. Moving whole Tile values previously caused large
        // stack staging copies in round five and is deliberately avoided.
        for (source, tile) in old.iter_mut().enumerate() {
            for slot in 0..SLOTS {
                if let Some(p) = tile.owners[slot].take() {
                    let color = if MODE == 1 {
                        ((tile.header.routes >> (4 * slot)) & 15) as usize
                    } else if MODE == 0 {
                        self.arena.color(p)
                    } else {
                        0
                    };
                    let destination = if new_bits <= old_bits {
                        if COUNT {
                            self.stats.source_index_routes += 1;
                        }
                        source & (n - 1)
                    } else if projected {
                        let extra = (color >> (old_bits - self.origin))
                            & ((1usize << (new_bits - old_bits)) - 1);
                        if COUNT {
                            self.stats.projected_routes += 1;
                        }
                        source | (extra << old_bits)
                    } else {
                        if COUNT {
                            self.stats.native_hash_routes += 1;
                        }
                        unsafe { p.as_ref().hash as usize & (n - 1) }
                    };
                    self.place(destination, p, tile.header.tags[slot], color);
                }
            }
            let mut cursor = tile.header.spill.take();
            while let Some(mut p) = cursor {
                // A spill already requires its native next pointer. Charge
                // cached hash routing for every control rather than hiding it.
                let node = unsafe { p.as_mut() };
                cursor = node.next.take();
                let destination = node.hash as usize & (n - 1);
                let color = ((node.hash >> self.origin) & 15) as usize;
                if COUNT {
                    self.stats.native_hash_routes += 1;
                }
                self.place(destination, p, tag(node.hash), color);
            }
        }
        if COUNT {
            self.stats.rebuilds += 1;
        }
    }
    pub fn footprint(&self) -> Footprint {
        let mut result = Footprint {
            directory_bytes: self.tiles.capacity() * size_of::<Tile<K, V>>(),
            arena_bytes: self.arena.slabs.len() * self.arena.layout.size(),
            live_nodes: self.len,
            tile_count: self.tiles.len(),
            slab_count: self.arena.slabs.len(),
            stride: self.arena.stride,
            color_counts: [0; COLORS],
            main_nodes: 0,
            spill_nodes: 0,
            origin_bits: self.origin,
            current_bits: self.tiles.len().trailing_zeros(),
        };
        for tile in &self.tiles {
            for &p in tile.owners.iter().flatten() {
                result.main_nodes += 1;
                result.color_counts[self.arena.color(p)] += 1;
            }
            let mut cursor = tile.header.spill;
            while let Some(p) = cursor {
                result.spill_nodes += 1;
                result.color_counts[self.arena.color(p)] += 1;
                cursor = unsafe { p.as_ref().next };
            }
        }
        result
    }
}
impl<K, V, S, const MODE: u8, const COUNT: bool> Map<K, V, S, MODE, COUNT> {
    fn drop_remaining(&mut self) {
        for tile in &mut self.tiles {
            for p in tile.owners.iter_mut().filter_map(Option::take) {
                // SAFETY: each live node appears in exactly one owner slot
                // or one acyclic spill list. Never Box::from_raw an arena slot.
                unsafe {
                    p.as_ptr().drop_in_place();
                }
            }
            while let Some(p) = tile.header.spill.take() {
                tile.header.spill = unsafe { p.as_ref().next };
                unsafe {
                    p.as_ptr().drop_in_place();
                }
            }
        }
    }
}
struct DrainGuard<'a, K, V, S, const MODE: u8, const COUNT: bool>(
    &'a mut Map<K, V, S, MODE, COUNT>,
);
impl<K, V, S, const MODE: u8, const COUNT: bool> Drop for DrainGuard<'_, K, V, S, MODE, COUNT> {
    fn drop(&mut self) {
        self.0.drop_remaining();
    }
}
impl<K, V, S, const MODE: u8, const COUNT: bool> Drop for Map<K, V, S, MODE, COUNT> {
    fn drop(&mut self) {
        // If one user destructor panics, the guard drains the remaining live
        // nodes before Arena frees their storage. No allocation on this path.
        let guard = DrainGuard(self);
        guard.0.drop_remaining();
        std::mem::forget(guard);
        // Arena's ordinary field destructor frees each original allocation.
    }
}

#[cfg(test)]
mod tests;
