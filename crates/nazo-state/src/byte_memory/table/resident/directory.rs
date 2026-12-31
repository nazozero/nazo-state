use super::{
    Arc, Deref, DerefMut, HashBytes, HashTable, MemberState, NativeHash, NativeSequence,
    NativeZSet, OnceLock, RandomState, Totals, io,
};
#[cfg(feature = "vector")]
use super::{Bucket, RetiredPayload};

mod expiry;
pub(super) use expiry::MemberTimes;

pub(super) fn invalidate_image(
    cache: &mut OnceLock<Box<[u8]>>,
    totals: &Totals,
) -> Option<Box<[u8]>> {
    let image = cache.take()?;
    totals.resident_delta(image.len().wrapping_neg());
    Some(image)
}

pub(super) fn cached_image<'a>(
    cache: &'a OnceLock<Box<[u8]>>,
    totals: &Totals,
    encode: impl FnOnce() -> Box<[u8]>,
) -> &'a [u8] {
    cache.get_or_init(|| {
        let bytes = encode();
        totals.resident_delta(bytes.len());
        bytes
    })
}

// Only long keys have a suffix. Looking up the key must never build the image.
pub(crate) enum Payload<B> {
    Raw(B),
    Native(Box<Container>),
}
pub(crate) enum Container {
    Set(NativeSet),
    Hash(NativeHash),
    Sequence(NativeSequence),
    ZSet(NativeZSet),
    #[cfg(feature = "vector")]
    Vector(ResidentVector),
}

#[cfg(feature = "vector")]
pub struct ResidentVector {
    pub(crate) inner: Arc<crate::native::vector::diskann_store::NativeVector>,
    suffix: Box<[u8]>,
    image: OnceLock<Box<[u8]>>,
    totals: Arc<Totals>,
}

#[cfg(feature = "vector")]
impl ResidentVector {
    pub(crate) fn new(
        inner: Arc<crate::native::vector::diskann_store::NativeVector>,
        key: &[u8],
        totals: Arc<Totals>,
    ) -> Self {
        let suffix = if key.len() > super::SHORT_KEY {
            key.into()
        } else {
            Box::default()
        };
        inner.attach_totals(totals.clone());
        Self {
            inner,
            suffix,
            image: OnceLock::new(),
            totals,
        }
    }
    pub(crate) fn allocated(&self) -> usize {
        self.owner_bytes() + self.inner.memory_bytes() + self.image.get().map_or(0, |b| b.len())
    }
    pub(super) fn invalidate(&mut self) -> Option<Box<[u8]>> {
        invalidate_image(&mut self.image, &self.totals)
    }
    pub(super) fn encode(&self) -> Box<[u8]> {
        let mut raw = self.inner.encode_canonical();
        raw.extend_from_slice(&self.suffix);
        raw.into_boxed_slice()
    }
    pub(crate) fn has_image(&self) -> bool {
        self.image.get().is_some()
    }
    pub(crate) fn borrow_vector(&self) -> &[u8] {
        let image = self.image();
        &image[..image.len() - self.suffix.len()]
    }
    pub(in crate::byte_memory) fn owned_value(&self) -> Vec<u8> {
        if let Some(image) = self.image.get() {
            return image[..image.len() - self.suffix.len()].to_vec();
        }
        let _writers = self.inner.writers();
        self.inner.encode_canonical()
    }
    pub(super) fn image(&self) -> &[u8] {
        if let Some(image) = self.image.get() {
            return image;
        }
        let _writers = self.inner.writers();
        cached_image(&self.image, &self.totals, || self.encode())
    }
    pub(super) fn len(&self) -> usize {
        self.suffix.len()
    }
    pub(super) fn owner_bytes(&self) -> usize {
        // The table owns the boxed container and key. The index and cached
        // image publish their own changes through Totals.resident.
        size_of::<Container>() + self.suffix.len()
    }
    pub(super) fn suffix(&self) -> &[u8] {
        &self.suffix
    }
    pub(super) fn into_image(mut self) -> Box<[u8]> {
        self.invalidate().unwrap_or_else(|| self.encode())
    }
}

#[cfg(feature = "vector")]
impl super::Table {
    pub(in crate::byte_memory) fn resident_vector(&self, b: Bucket) -> Option<&ResidentVector> {
        match self.container(b)? {
            Container::Vector(base) => Some(base),
            _ => None,
        }
    }
    pub(in crate::byte_memory) fn invalidate_vector(
        &mut self,
        b: Bucket,
    ) -> Option<RetiredPayload> {
        match b {
            Bucket::Short(_) => None,
            Bucket::Heap(i) => match &mut self.heap.rows.get_bucket_mut(i)?.body.data {
                Payload::Native(c) => match c.as_mut() {
                    Container::Vector(v) => v.invalidate(),
                    _ => None,
                },
                _ => None,
            },
            Bucket::Long(i) => match &mut self.long.rows.get_bucket_mut(i)?.body.bytes {
                Payload::Native(c) => match c.as_mut() {
                    Container::Vector(v) => v.invalidate(),
                    _ => None,
                },
                _ => None,
            },
        }
        .map(|bytes| Payload::Raw(bytes.into_vec()))
    }

    pub(super) fn prepare_vector(
        &self,
        b: super::Bucket,
        key: &[u8],
        totals: &Arc<Totals>,
    ) -> io::Result<Option<ResidentVector>> {
        use crate::native::vector::diskann_store::{NativeVector, is_vector_image};
        if matches!(b, super::Bucket::Short(_)) || self.is_container(b) {
            return Ok(None);
        }
        let raw = self.physical_entry(b).value;
        if !is_vector_image(raw) {
            return Ok(None);
        }
        let nv = NativeVector::decode_canonical(raw)?;
        Ok(Some(ResidentVector::new(nv, key, totals.clone())))
    }

    // Publish a resident row directly. A canonical image can already occupy
    // the key during promotion; replace it under the same table write guard.
    pub(in crate::byte_memory) fn install_vector(
        &mut self,
        hasher: &RandomState,
        hash: u64,
        key: &[u8],
        vector: ResidentVector,
        deadline: Option<super::Instant>,
        protected: bool,
    ) -> Option<super::super::RetiredPayload> {
        use super::{Heap, Packed, SHORT_KEY, Storage};
        let old = self.find(hash, key);
        let word = self.capture_access(old);
        let retired = old.and_then(|bucket| self.remove(bucket));
        let value = Box::new(Container::Vector(vector));
        if key.len() <= SHORT_KEY {
            let mut body = Heap::owned(key, Vec::new());
            body.data = Payload::Native(value);
            body.set_no_evict(protected);
            self.heap.insert_body(hasher, hash, body, None);
            if deadline.is_some() {
                let slot = self.heap.find(hash, key).expect("inserted vector");
                self.assign_heap_deadline(slot, deadline);
            }
        } else {
            // The resident vector owns the suffix and has no inline bytes.
            let mut body = Packed {
                bytes: Payload::Native(value),
                value_len: 0,
            };
            body.set_no_evict(protected);
            self.long.insert_body(hasher, hash, body, deadline);
        }
        self.finish_access(hash, key, word, old.is_none());
        retired
    }
}

#[cfg(feature = "vector")]
impl Drop for ResidentVector {
    fn drop(&mut self) {
        let _ = invalidate_image(&mut self.image, &self.totals);
    }
}
impl Container {
    pub(in crate::byte_memory::table) fn memory(&self) -> (usize, &'static str, &'static str) {
        match self {
            Self::Set(s) => (s.allocated(), "set", "native-set"),
            Self::Hash(s) => (s.allocated(), "hash", "native-hash"),
            Self::Sequence(s) => s.memory(),
            Self::ZSet(z) => (z.allocated(), "zset", "native-zset"),
            #[cfg(feature = "vector")]
            Self::Vector(v) => (v.allocated(), "vectorset", "native-vector"),
        }
    }
    fn invalidate(&mut self) -> Option<Box<[u8]>> {
        match self {
            Self::Set(s) => s.invalidate(),
            Self::Hash(s) => s.invalidate(),
            Self::Sequence(s) => s.invalidate(),
            Self::ZSet(s) => s.invalidate(),
            #[cfg(feature = "vector")]
            Self::Vector(v) => v.invalidate(),
        }
    }
    fn encode(&self) -> Box<[u8]> {
        match self {
            Self::Set(s) => s.encode(),
            Self::Hash(s) => s.encode(),
            Self::Sequence(s) => s.encode(),
            Self::ZSet(s) => s.encode(),
            #[cfg(feature = "vector")]
            Self::Vector(v) => v.encode(),
        }
    }
    fn image(&self) -> &[u8] {
        match self {
            Self::Set(s) => s.image(),
            Self::Hash(s) => s.image(),
            Self::Sequence(s) => s.image(),
            Self::ZSet(s) => s.image(),
            #[cfg(feature = "vector")]
            Self::Vector(v) => v.image(),
        }
    }
    fn len(&self) -> usize {
        match self {
            Self::Set(s) => s.len(),
            Self::Hash(s) => s.len(),
            Self::Sequence(s) => s.len(),
            Self::ZSet(s) => s.len(),
            #[cfg(feature = "vector")]
            Self::Vector(v) => v.len(),
        }
    }
    fn owner_bytes(&self) -> usize {
        match self {
            Self::Set(s) => s.owner_bytes(),
            Self::Hash(s) => s.owner_bytes(),
            Self::Sequence(s) => s.owner_bytes(),
            Self::ZSet(s) => s.owner_bytes(),
            #[cfg(feature = "vector")]
            Self::Vector(v) => v.owner_bytes(),
        }
    }
    pub(in crate::byte_memory::table) fn suffix(&self) -> &[u8] {
        match self {
            Self::Set(s) => s.suffix(),
            Self::Hash(s) => s.suffix(),
            Self::Sequence(s) => s.suffix(),
            Self::ZSet(s) => s.suffix(),
            #[cfg(feature = "vector")]
            Self::Vector(v) => v.suffix(),
        }
    }
    pub(in crate::byte_memory::table) fn snapshot(&self) -> crate::byte_memory::SnapshotValue<'_> {
        use crate::byte_memory::SnapshotValue;
        match self {
            Self::Set(s) => SnapshotValue::Set(s),
            Self::Hash(s) => SnapshotValue::Hash(s),
            Self::Sequence(s) => SnapshotValue::Sequence(s),
            Self::ZSet(s) => SnapshotValue::ZSet(s),
            #[cfg(feature = "vector")]
            Self::Vector(v) => SnapshotValue::Vector(v),
        }
    }
    fn into_image(self) -> Box<[u8]> {
        match self {
            Self::Set(s) => s.into_image(),
            Self::Hash(s) => s.into_image(),
            Self::Sequence(s) => s.into_image(),
            Self::ZSet(s) => s.into_image(),
            #[cfg(feature = "vector")]
            Self::Vector(v) => v.into_image(),
        }
    }
}

pub(super) const MAX_ITEMS: usize = 128;
pub(super) const INITIAL_ITEMS: usize = MAX_ITEMS * 3 / 4;
#[derive(Default)]
pub struct Leaf {
    high: u64,
    pub(super) data: Vec<u8>,
    pub(super) count: usize,
    pub(super) stride: usize,
    anchors: Option<Box<[usize; MAX_ITEMS / Leaf::STEP]>>,
}
pub(super) fn prefix(x: &[u8]) -> u64 {
    if let Some(word) = x.first_chunk() {
        return u64::from_be_bytes(*word);
    }
    let mut buf = [0; 8];
    buf[..x.len()].copy_from_slice(x);
    u64::from_be_bytes(buf)
}
// A tied word proves equality through the shorter prefix, even
// when the word contains zero padding. Only the suffix remains.
#[inline]
pub(super) fn compare_name(y: &[u8], x: &[u8], word: u64) -> std::cmp::Ordering {
    prefix(y).cmp(&word).then_with(|| {
        if x.len().min(y.len()) <= size_of::<u64>() {
            y.len().cmp(&x.len())
        } else {
            y[8..].cmp(&x[8..])
        }
    })
}
// Narrow by an order-preserving prefix before dereferencing a leaf.
// Resolve ties using the full binary name, including trailing zeroes.
#[inline]
pub(super) fn locate_name<L>(
    leaves: &[L],
    x: &[u8],
    high: impl Fn(&L) -> u64,
    count: impl Fn(&L) -> usize,
    get: impl Fn(&L, usize) -> &[u8],
    search: impl Fn(&L, u64) -> Result<usize, usize>,
) -> (usize, Result<usize, usize>) {
    if leaves.is_empty() {
        return (0, Err(0));
    }
    let word = prefix(x);
    // Directory words are in key order. Dereference a leaf only for a
    // prefix tie, including variable length names ending in zero bytes.
    let mut i = leaves.partition_point(|l| high(l) < word);
    if let Some(l) = leaves.get(i)
        && high(l) == word
        && get(l, count(l) - 1) < x
    {
        i += 1;
        i += leaves[i..].partition_point(|l| high(l) == word && get(l, count(l) - 1) < x);
    }
    // The directory has already compared the last upper bound, including
    // tied suffixes. A past-end key belongs after that leaf's final row.
    let Some(l) = leaves.get(i) else {
        let last = leaves.len() - 1;
        return (last, Err(count(&leaves[last])));
    };
    (i, search(l, word))
}

#[inline]
pub(super) fn search_leaf<'a>(
    range: std::ops::Range<usize>,
    x: &[u8],
    word: u64,
    get: impl Fn(usize) -> &'a [u8],
) -> Result<usize, usize> {
    let (mut left, mut right) = (range.start, range.end);
    while left < right {
        let mid = (left + right) / 2;
        let y = get(mid);
        match compare_name(y, x, word) {
            std::cmp::Ordering::Less => left = mid + 1,
            std::cmp::Ordering::Greater => right = mid,
            std::cmp::Ordering::Equal => return Ok(mid),
        }
    }
    Err(left)
}
impl Leaf {
    const STEP: usize = 16;
    pub(super) fn len(&self) -> usize {
        self.count
    }
    fn width(&self, pos: usize) -> usize {
        4 + u32::from_le_bytes(self.data[pos..pos + 4].try_into().unwrap()) as usize
    }
    fn start(&self, i: usize) -> usize {
        if self.stride != 0 {
            return i * self.stride;
        }
        if i == self.count {
            return self.data.len();
        }
        let block = i / Self::STEP;
        let mut at = if block == 0 {
            0
        } else {
            self.anchors.as_ref().unwrap()[block - 1]
        };
        for _ in 0..i % Self::STEP {
            at += self.width(at);
        }
        at
    }
    pub(super) fn get(&self, i: usize) -> &[u8] {
        let at = self.start(i);
        let width = if self.stride == 0 {
            self.width(at)
        } else {
            self.stride
        };
        &self.data[at + 4..at + width]
    }
    pub(super) fn capacity(&self) -> usize {
        self.anchors.as_deref().map_or(0, std::mem::size_of_val) + self.data.capacity()
    }
    pub(super) fn refresh(&mut self) {
        self.high = prefix(self.get(self.count - 1));
    }
    // Canonical records are authoritative. Equal-width leaves need no directory.
    pub(super) fn reindex(&mut self) {
        if self.count == 0 {
            self.anchors = None;
            self.stride = 0;
            return;
        }
        let first = self.width(0);
        let mut uniform = true;
        let mut anchors = [0; MAX_ITEMS / Self::STEP];
        let mut at = 0;
        for i in 0..self.count {
            if i != 0 && i.is_multiple_of(Self::STEP) {
                anchors[i / Self::STEP - 1] = at;
            }
            let w = self.width(at);
            uniform &= w == first;
            at += w;
        }
        self.stride = if uniform { first } else { 0 };
        if uniform || self.count <= Self::STEP {
            self.anchors = None;
        } else {
            // Includes the transient 129th record before a split.
            **self.anchors.get_or_insert_with(Box::default) = anchors;
        }
    }
    fn split(&mut self) -> Self {
        let mid = self.count / 2;
        let mut right = Self {
            high: self.high,
            data: self.data.split_off(self.start(mid)),
            count: self.count - mid,
            stride: self.stride,
            ..Self::default()
        };
        self.count = mid;
        if self.stride == 0 {
            self.reindex();
            right.reindex();
        }
        self.data.shrink_to_fit();
        self.refresh();
        right
    }
    fn insert(&mut self, i: usize, x: &[u8]) {
        let at = self.start(i);
        let n = self.data.len();
        let width = 4 + x.len();
        if n + width > self.data.capacity() {
            self.data.reserve_exact(width.max(n / 4));
        }
        self.data.extend_from_slice(&(x.len() as u32).to_le_bytes());
        self.data.extend_from_slice(x);
        if at != n {
            self.data.copy_within(at..n, at + width);
            self.data[at..at + 4].copy_from_slice(&(x.len() as u32).to_le_bytes());
            self.data[at + 4..at + width].copy_from_slice(x);
        }
        self.count += 1;
        if self.stride != width {
            self.reindex();
        }
        if i + 1 == self.count {
            self.high = prefix(x);
        }
    }
    fn remove(&mut self, i: usize) {
        let at = self.start(i);
        let width = if self.stride == 0 {
            self.width(at)
        } else {
            self.stride
        };
        self.data.drain(at..at + width);
        self.count -= 1;
        if self.stride == 0 {
            self.reindex();
        }
        if i == self.count && i != 0 {
            self.refresh();
        }
    }
}
pub type NativeSet = Directory<Leaf>;
pub struct Directory<L> {
    pub(super) terms: Option<Box<MemberTimes>>,
    pub(super) suffix: Box<[u8]>,
    pub(super) leaves: Vec<L>,
    pub(super) storage: usize,
    pub(super) count: usize,
    pub(super) bytes: usize,
    pub(super) image: OnceLock<Box<[u8]>>,
    pub(super) totals: Arc<Totals>,
}
impl<L> Directory<L> {
    pub(crate) fn has_terms(&self) -> bool {
        self.terms.is_some()
    }

    // Index offsets refer to the encoded records, including per-item bytes
    // omitted from each resident leaf.
    pub(super) fn write_header(
        &self,
        out: &mut impl io::Write,
        tag: u8,
        overhead: usize,
        layout: impl Fn(&L) -> (usize, usize),
        offset: impl Fn(&L, usize) -> usize,
    ) -> io::Result<bool> {
        use crate::native::ordered::{STRIDE, index_size};
        let indexed = index_size(self.count) != 0;
        let tag = if indexed {
            tag.to_ascii_uppercase()
        } else {
            tag
        };
        out.write_all(&[crate::native::ESC, tag])?;
        out.write_all(&(self.count as u32).to_le_bytes())?;
        if indexed {
            let mut base = 0;
            let mut start = 0;
            let mut next = STRIDE;
            for leaf in &self.leaves {
                let (count, bytes) = layout(leaf);
                while next < start + count {
                    let position = base + offset(leaf, next - start) + next * overhead;
                    out.write_all(&(position as u64).to_le_bytes())?;
                    next += STRIDE;
                }
                start += count;
                base += bytes;
            }
        }
        Ok(indexed)
    }

    pub(in crate::byte_memory::table) fn allocated(&self) -> usize {
        self.owner_bytes() + self.image.get().map_or(0, |b| b.len())
    }
    pub(in crate::byte_memory::table) fn suffix(&self) -> &[u8] {
        &self.suffix
    }
    // Structural ownership is charged by the same row delta as for raw
    // bytes. Only images created by shared readers need a separate counter.
    fn owner_bytes(&self) -> usize {
        size_of::<Container>()
            + self.storage
            + self.leaves.capacity() * size_of::<L>()
            + self.suffix.len()
            + self.terms.as_ref().map_or(0, |t| t.allocated())
    }
    pub(super) fn invalidate(&mut self) -> Option<Box<[u8]>> {
        invalidate_image(&mut self.image, &self.totals)
    }
    pub(in crate::byte_memory) fn empty(suffix: &[u8], totals: &Arc<Totals>) -> Box<Self> {
        Box::new(Self {
            terms: None,
            suffix: suffix.into(),
            leaves: Vec::new(),
            storage: 0,
            count: 0,
            bytes: 0,
            image: OnceLock::new(),
            totals: totals.clone(),
        })
    }
}
impl NativeSet {
    pub(super) fn len(&self) -> usize {
        let n = self.count;
        self.suffix.len()
            + 6
            + crate::native::ordered::index_size(n)
            + if self.terms.is_some() { 16 * n } else { 4 * n }
            + self.bytes
    }
    pub(crate) fn visit_overlay(
        &self,
        d: &std::collections::BTreeMap<Vec<u8>, MemberState>,
        mut visit: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        let mut edits = d.iter().peekable();
        for x in self.sorted() {
            while let Some((m, add)) = edits.next_if(|(m, _)| m.as_slice() < x) {
                if add.live() {
                    visit(m)?;
                }
            }
            if edits
                .next_if(|(m, _)| m.as_slice() == x)
                .is_none_or(|(_, add)| add.live())
            {
                visit(x)?;
            }
        }
        for (m, add) in edits {
            if add.live() {
                visit(m)?;
            }
        }
        Ok(())
    }
    pub(crate) fn sorted(&self) -> impl Iterator<Item = &[u8]> {
        self.leaves.iter().flat_map(|leaf| {
            let mut data = leaf.data.as_slice();
            (0..leaf.len()).map(move |_| {
                let width = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
                let x = &data[4..4 + width];
                data = &data[4 + width..];
                x
            })
        })
    }
    #[inline]
    pub(crate) fn cursor(&self) -> NativeSetCursor<'_> {
        NativeSetCursor::new(self)
    }
    pub(in crate::byte_memory) fn owned_value(&self) -> Vec<u8> {
        if let Some(image) = self.image.get() {
            return image[..image.len() - self.suffix.len()].to_vec();
        }
        self.encode_members()
    }
    pub(crate) fn canonical_len(&self) -> usize {
        self.len() - self.suffix.len()
    }
    pub(crate) fn write_members(&self, mut out: impl std::io::Write) -> io::Result<()> {
        let timed = self.terms.is_some();
        self.write_header(
            &mut out,
            if timed { b'u' } else { b's' },
            if timed { 12 } else { 0 },
            |leaf| (leaf.len(), leaf.data.len()),
            Leaf::start,
        )?;
        if let Some(terms) = &self.terms {
            for x in self.sorted() {
                let ms = terms.get(x).unwrap_or(0);
                out.write_all(&(x.len() as u32).to_le_bytes())?;
                out.write_all(x)?;
                out.write_all(&8u32.to_le_bytes())?;
                out.write_all(&ms.to_le_bytes())?;
            }
        } else {
            for leaf in &self.leaves {
                out.write_all(&leaf.data)?;
            }
        }
        Ok(())
    }
    pub(super) fn encode_members(&self) -> Vec<u8> {
        let mut value = Vec::with_capacity(self.len());
        self.write_members(&mut value).expect("writing into a Vec");
        value
    }
    pub(super) fn encode(&self) -> Box<[u8]> {
        let mut value = self.encode_members();
        value.extend_from_slice(&self.suffix);
        debug_assert_eq!(value.len(), self.len());
        value.into_boxed_slice()
    }
    pub(in crate::byte_memory) fn borrow_members(&self) -> &[u8] {
        &self.image()[..self.canonical_len()]
    }
    fn image(&self) -> &[u8] {
        cached_image(&self.image, &self.totals, || self.encode())
    }
    fn into_image(mut self) -> Box<[u8]> {
        self.invalidate().unwrap_or_else(|| self.encode())
    }
    fn locate(&self, x: &[u8]) -> (usize, Result<usize, usize>) {
        locate_name(
            &self.leaves,
            x,
            |l| l.high,
            |l| l.len(),
            |l, i| l.get(i),
            |l, word| search_leaf(0..l.len(), x, word, |i| l.get(i)),
        )
    }
    pub(crate) fn contains(&self, x: &[u8]) -> bool {
        self.count != 0 && self.locate(x).1.is_ok()
    }
}

/// Zero-allocation sorted cursor over a resident `NativeSet` with leaf-prefix skipping.
pub(crate) struct NativeSetCursor<'a> {
    set: &'a NativeSet,
    leaf_idx: usize,
    item_idx: usize,
    rest: &'a [u8],
    current: &'a [u8],
}

impl<'a> NativeSetCursor<'a> {
    #[inline]
    pub(crate) fn new(set: &'a NativeSet) -> Self {
        let mut cursor = Self {
            set,
            leaf_idx: 0,
            item_idx: 0,
            rest: &[],
            current: &[],
        };
        if set.count != 0 && !set.leaves.is_empty() {
            cursor.load_leaf(0, 0);
        } else {
            cursor.leaf_idx = set.leaves.len();
        }
        cursor
    }

    #[inline(always)]
    fn load_leaf(&mut self, leaf_idx: usize, item_idx: usize) {
        self.leaf_idx = leaf_idx;
        self.item_idx = item_idx;
        let leaf = &self.set.leaves[leaf_idx];
        let at = if item_idx == 0 {
            0
        } else {
            leaf.start(item_idx)
        };
        let slice = &leaf.data[at..];
        let width = u32::from_le_bytes(slice[..4].try_into().unwrap()) as usize;
        self.current = &slice[4..4 + width];
        self.rest = &slice[4 + width..];
    }

    #[inline(always)]
    pub(crate) fn len(&self) -> usize {
        self.set.count
    }

    #[inline(always)]
    pub(crate) fn current(&self) -> Option<&'a [u8]> {
        (self.leaf_idx < self.set.leaves.len()).then_some(self.current)
    }

    #[inline(always)]
    pub(crate) fn next_item(&mut self) -> Option<&'a [u8]> {
        let leaf = self.set.leaves.get(self.leaf_idx)?;
        self.item_idx += 1;
        if self.item_idx < leaf.len() {
            let width = u32::from_le_bytes(self.rest[..4].try_into().unwrap()) as usize;
            self.current = &self.rest[4..4 + width];
            self.rest = &self.rest[4 + width..];
            return Some(self.current);
        }
        self.leaf_idx += 1;
        if self.leaf_idx >= self.set.leaves.len() {
            return None;
        }
        self.load_leaf(self.leaf_idx, 0);
        Some(self.current)
    }

    #[inline]
    pub(crate) fn seek(&mut self, target: &[u8]) -> Option<&'a [u8]> {
        if self.leaf_idx >= self.set.leaves.len() {
            return None;
        }
        if self.current >= target {
            return Some(self.current);
        }
        let word = prefix(target);
        let cur_leaf = &self.set.leaves[self.leaf_idx];
        if cur_leaf.high < word
            || (cur_leaf.high == word && cur_leaf.get(cur_leaf.len() - 1) < target)
        {
            let tail = &self.set.leaves[self.leaf_idx + 1..];
            let mut rel = tail.partition_point(|l| l.high < word);
            if let Some(l) = tail.get(rel)
                && l.high == word
                && l.get(l.len() - 1) < target
            {
                rel += 1;
                rel +=
                    tail[rel..].partition_point(|l| l.high == word && l.get(l.len() - 1) < target);
            }
            let target_leaf = self.leaf_idx + 1 + rel;
            if target_leaf >= self.set.leaves.len() {
                self.leaf_idx = self.set.leaves.len();
                return None;
            }
            let leaf = &self.set.leaves[target_leaf];
            let pos = match search_leaf(0..leaf.len(), target, word, |i| leaf.get(i)) {
                Ok(i) | Err(i) => i,
            };
            self.load_leaf(target_leaf, pos);
            return Some(self.current);
        }
        if cur_leaf.len() - self.item_idx > 12 {
            let pos = match search_leaf(self.item_idx + 1..cur_leaf.len(), target, word, |i| {
                cur_leaf.get(i)
            }) {
                Ok(i) | Err(i) => i,
            };
            self.load_leaf(self.leaf_idx, pos);
            return Some(self.current);
        }
        while self.current < target {
            let val = self.next_item()?;
            if val >= target {
                return Some(val);
            }
        }
        Some(self.current)
    }
}

impl NativeSet {
    pub(crate) fn deadline(&self, x: &[u8]) -> Option<u64> {
        self.terms.as_ref()?.get(x)
    }
    pub(crate) fn state(&self, x: &[u8]) -> MemberState {
        if let Some(t) = &self.terms
            && let Some(stamp) = t.get(x)
        {
            MemberState::present(stamp)
        } else if self.contains(x) {
            MemberState::Permanent
        } else {
            MemberState::Absent
        }
    }
    pub(super) fn apply_state(&mut self, x: &[u8], state: MemberState) {
        match state {
            MemberState::Absent => self.apply_member(x, false),
            MemberState::Permanent => self.apply_member(x, true),
            MemberState::Until(stamp) => {
                if !self.contains(x) {
                    assert!(self.change(x, true));
                }
                self.terms
                    .get_or_insert_with(MemberTimes::new)
                    .put(x, stamp.get());
            }
        }
    }
    fn apply_member(&mut self, x: &[u8], add: bool) {
        if let Some(terms) = &mut self.terms
            && terms.remove(x)
        {
            if terms.items.is_empty() {
                self.terms = None;
            }
            if add {
                return;
            }
        }
        assert!(self.change(x, add));
    }
    pub(super) fn change(&mut self, x: &[u8], add: bool) -> bool {
        let (i, pos) = self.locate(x);
        if pos.is_ok() == add {
            return false;
        }
        let leaf = &mut self.leaves[i];
        self.storage -= leaf.capacity();
        match pos {
            Ok(j) => {
                leaf.remove(j);
                self.bytes -= x.len();
                self.count -= 1;
                if leaf.len() == 0 {
                    self.leaves.remove(i);
                } else {
                    self.storage += leaf.capacity();
                }
            }
            Err(j) => {
                leaf.insert(j, x);
                self.bytes += x.len();
                self.count += 1;
                if leaf.len() > MAX_ITEMS {
                    let right = leaf.split();
                    self.storage += right.capacity() + leaf.capacity();
                    self.leaves.insert(i + 1, right);
                } else {
                    self.storage += leaf.capacity();
                }
            }
        }
        true
    }
}
impl<L> Drop for Directory<L> {
    fn drop(&mut self) {
        #[cfg(test)]
        super::tests::RELEASE.with(|probe| {
            if let Some(check) = probe.take() {
                check()
            }
        });
        if let Some(image) = self.image.get() {
            self.totals.resident_delta(image.len().wrapping_neg());
        }
    }
}
impl<B: AsRef<[u8]> + From<Box<[u8]>> + Into<Vec<u8>>> Payload<B> {
    pub(super) fn set_mut(&mut self) -> Option<&mut NativeSet> {
        if let Self::Native(c) = self
            && let Container::Set(s) = c.as_mut()
        {
            Some(s)
        } else {
            None
        }
    }
    pub(super) fn invalidate_image(&mut self) -> Option<Box<[u8]>> {
        match self {
            Self::Raw(_) => None,
            Self::Native(s) => s.invalidate(),
        }
    }
    pub(super) fn detach(&mut self) -> Option<crate::byte_memory::table::RetiredPayload> {
        let bytes = match self {
            Self::Raw(_) => return None,
            Self::Native(s) => s.invalidate().unwrap_or_else(|| s.encode()),
        };
        Some(std::mem::replace(self, Self::Raw(bytes.into())).into_owner())
    }
    pub(in crate::byte_memory::table) fn raw_mut(&mut self) -> &mut B {
        if !matches!(self, Self::Raw(_)) {
            let old = std::mem::replace(self, Self::Raw(B::from(Box::default())));
            let bytes = match old {
                Self::Native(s) => s.into_image(),
                _ => unreachable!(),
            };
            *self = Self::Raw(bytes.into());
        }
        let Self::Raw(b) = self else { unreachable!() };
        b
    }
    pub(in crate::byte_memory::table) fn len(&self) -> usize {
        match self {
            Self::Raw(b) => b.as_ref().len(),
            Self::Native(s) => s.len(),
        }
    }
    pub(in crate::byte_memory::table) fn into_owner(self) -> Payload<Vec<u8>> {
        match self {
            Self::Raw(b) => Payload::Raw(b.into()),
            Self::Native(s) => Payload::Native(s),
        }
    }
    pub(in crate::byte_memory::table) fn into_vec(self) -> Vec<u8> {
        match self {
            Self::Raw(b) => b.into(),
            Self::Native(s) => s.into_image().into_vec(),
        }
    }
}
impl Payload<Box<[u8]>> {
    pub(in crate::byte_memory::table) fn capacity(&self) -> usize {
        match self {
            Self::Raw(v) => v.len(),
            Self::Native(s) => s.owner_bytes(),
        }
    }
}
impl Payload<Vec<u8>> {
    pub(in crate::byte_memory::table) fn capacity(&self) -> usize {
        match self {
            Self::Raw(v) => v.capacity(),
            Self::Native(s) => s.owner_bytes(),
        }
    }
    pub(in crate::byte_memory::table) fn clear(&mut self) {
        self.raw_mut().clear()
    }
    pub(in crate::byte_memory::table) fn extend_from_slice(&mut self, v: &[u8]) {
        self.raw_mut().extend_from_slice(v)
    }
}
impl<B: AsRef<[u8]>> Deref for Payload<B> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Self::Raw(v) => v.as_ref(),
            Self::Native(s) => s.image(),
        }
    }
}
impl<B: AsRef<[u8]> + AsMut<[u8]> + From<Box<[u8]>> + Into<Vec<u8>>> DerefMut for Payload<B> {
    fn deref_mut(&mut self) -> &mut [u8] {
        self.raw_mut().as_mut()
    }
}
