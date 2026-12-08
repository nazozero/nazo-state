//! A compressed hash radix tree. A snapshot shares page roots and a writer
//! detaches shared pages on its search path. Leaves own physical records.
use std::sync::Arc;

const INLINE: usize = 14;

#[derive(Clone)]
#[cfg_attr(not(feature = "extent-cells"), derive(Debug, PartialEq, Eq))]
pub struct Value(Storage);
#[cfg(feature = "extent-cells")]
impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        self.bytes() == other.bytes()
    }
}
#[cfg(feature = "extent-cells")]
impl Eq for Value {}
#[cfg(feature = "extent-cells")]
impl std::fmt::Debug for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Value").field(&self.bytes()).finish()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Storage {
    Inline {
        len: u8,
        bytes: [u8; INLINE],
    },
    Shared(Arc<Vec<u8>>),
    #[cfg(feature = "extent-cells")]
    Window {
        data: Arc<[u8]>,
        start: u16,
    },
}

impl Value {
    #[cfg(feature = "extent-cells")]
    pub(crate) fn from_extent(data: Arc<[u8]>, start: u16) -> Self {
        Self(Storage::Window { data, start })
    }

    pub fn from_vec(bytes: Vec<u8>) -> Self {
        if bytes.len() <= INLINE {
            Self::inline(&bytes)
        } else {
            // Immutable bytes do not benefit from a previous owner's reserve.
            let bytes = if bytes.capacity() - bytes.len() > bytes.len() {
                bytes.into_boxed_slice().into_vec()
            } else {
                bytes
            };
            Self(Storage::Shared(Arc::new(bytes)))
        }
    }

    pub fn from_slice(bytes: &[u8]) -> Self {
        if bytes.len() <= INLINE {
            Self::inline(bytes)
        } else {
            Self(Storage::Shared(Arc::new(bytes.to_vec())))
        }
    }

    fn inline(bytes: &[u8]) -> Self {
        let mut storage = [0; INLINE];
        storage[..bytes.len()].copy_from_slice(bytes);
        Self(Storage::Inline {
            len: bytes.len() as u8,
            bytes: storage,
        })
    }

    pub fn bytes(&self) -> &[u8] {
        match &self.0 {
            Storage::Inline { len, bytes } => &bytes[..usize::from(*len)],
            Storage::Shared(bytes) => bytes,
            #[cfg(feature = "extent-cells")]
            Storage::Window { data, start } => &data[usize::from(*start)..],
        }
    }

    pub fn patch(&mut self, offset: usize, bytes: &[u8]) -> bool {
        let Some(end) = offset.checked_add(bytes.len()) else {
            return false;
        };
        if end > self.bytes().len() {
            return false;
        }
        if bytes.is_empty() {
            return true;
        }
        let target = match &mut self.0 {
            Storage::Inline { bytes, .. } => &mut bytes[..],
            Storage::Shared(data) => Arc::make_mut(data).as_mut_slice(),
            #[cfg(feature = "extent-cells")]
            Storage::Window { data, start } => &mut Arc::make_mut(data)[usize::from(*start)..],
        };
        target[offset..end].copy_from_slice(bytes);
        true
    }

    pub fn into_vec(self) -> Vec<u8> {
        match self.0 {
            Storage::Inline { len, bytes } => bytes[..usize::from(len)].to_vec(),
            Storage::Shared(bytes) => Arc::unwrap_or_clone(bytes),
            #[cfg(feature = "extent-cells")]
            Storage::Window { data, start } => data[usize::from(start)..].to_vec(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Row {
    pub value: Value,
    pub deadline: u64,
}

#[cfg(any(not(feature = "hash-pages"), test))]
mod radix {
    use super::{Arc, Row, Value};
    const STRIDE: u32 = 3;
    const FANOUT: usize = 1 << STRIDE;
    const LEAF_LIMIT: usize = 24;

    #[derive(Clone)]
    struct Entry {
        hash: u64,
        key: Value,
        row: Row,
    }

    #[derive(Clone)]
    enum Body {
        Leaf(Vec<Entry>),
        Branch {
            // All children's lower (skipped) digits agree with this sample.
            sample: u64,
            shift: u32,
            mask: u8,
            children: Vec<Arc<Page>>,
        },
    }

    #[derive(Clone)]
    struct Page {
        first_deadline: u64,
        body: Body,
    }

    fn earliest(current: u64, other: u64) -> u64 {
        if current == 0 || (other != 0 && other < current) {
            other
        } else {
            current
        }
    }

    fn first_difference(bits: u64) -> u32 {
        if bits == 0 {
            64
        } else {
            bits.trailing_zeros() / STRIDE * STRIDE
        }
    }

    fn digit(hash: u64, shift: u32) -> u8 {
        ((hash >> shift) as u8) & (FANOUT as u8 - 1)
    }

    fn slot(mask: u8, bit: u8) -> usize {
        (mask & (bit - 1)).count_ones() as usize
    }

    fn find(entries: &[Entry], key: &[u8], hash: u64) -> Result<usize, usize> {
        entries.binary_search_by(|entry| {
            entry
                .hash
                .cmp(&hash)
                .then_with(|| entry.key.bytes().cmp(key))
        })
    }

    impl Page {
        fn leaf(entries: Vec<Entry>) -> Self {
            let first_deadline = entries
                .iter()
                .fold(0, |min, entry| earliest(min, entry.row.deadline));
            Self {
                body: Body::Leaf(entries),
                first_deadline,
            }
        }

        fn one(key: &[u8], hash: u64, row: Row) -> Arc<Self> {
            Arc::new(Self::leaf(vec![Entry {
                hash,
                key: Value::from_slice(key),
                row,
            }]))
        }

        fn split(&mut self) {
            let Body::Leaf(entries) = &mut self.body else {
                return;
            };
            if entries.len() <= LEAF_LIMIT || entries[0].hash == entries.last().unwrap().hash {
                return;
            }
            let sample = entries[0].hash;
            let difference = entries
                .iter()
                .fold(0, |bits, entry| bits | (sample ^ entry.hash));
            let shift = first_difference(difference);
            let mut buckets: [Vec<Entry>; FANOUT] = std::array::from_fn(|_| Vec::new());
            for entry in std::mem::take(entries) {
                buckets[digit(entry.hash, shift) as usize].push(entry);
            }
            let mut children = Vec::new();
            let mut mask = 0;
            for (i, bucket) in buckets.into_iter().enumerate() {
                if !bucket.is_empty() {
                    let mut page = Self::leaf(bucket);
                    page.split();
                    children.push(Arc::new(page));
                    mask |= 1 << i;
                }
            }
            self.body = Body::Branch {
                sample,
                shift,
                mask,
                children,
            };
        }

        fn refresh_deadline(&mut self, old: u64, new: u64) {
            if old != 0 && old == self.first_deadline && (new == 0 || new > old) {
                self.first_deadline = match &self.body {
                    Body::Leaf(entries) => entries
                        .iter()
                        .fold(0, |min, e| earliest(min, e.row.deadline)),
                    Body::Branch { children, .. } => children
                        .iter()
                        .fold(0, |min, page| earliest(min, page.first_deadline)),
                };
            } else {
                self.first_deadline = earliest(self.first_deadline, new);
            }
        }

        fn put(root: &mut Arc<Self>, key: &[u8], hash: u64, row: Row) -> Option<Row> {
            if let Body::Branch { sample, shift, .. } = &root.body {
                let divergence = first_difference(*sample ^ hash);
                if divergence < *shift {
                    let a = digit(*sample, divergence);
                    let b = digit(hash, divergence);
                    let min = earliest(root.first_deadline, row.deadline);
                    let previous = std::mem::replace(root, Self::one(key, hash, row));
                    let incoming = Arc::clone(root);
                    let children = if a < b {
                        vec![previous, incoming]
                    } else {
                        vec![incoming, previous]
                    };
                    *root = Arc::new(Self {
                        body: Body::Branch {
                            sample: hash,
                            shift: divergence,
                            mask: (1 << a) | (1 << b),
                            children,
                        },
                        first_deadline: min,
                    });
                    return None;
                }
            }
            let page = Arc::make_mut(root);
            match &mut page.body {
                Body::Leaf(entries) => {
                    let deadline = row.deadline;
                    match find(entries, key, hash) {
                        Ok(at) => {
                            let old = std::mem::replace(&mut entries[at].row, row);
                            page.refresh_deadline(old.deadline, deadline);
                            Some(old)
                        }
                        Err(at) => {
                            entries.insert(
                                at,
                                Entry {
                                    hash,
                                    key: Value::from_slice(key),
                                    row,
                                },
                            );
                            page.first_deadline = earliest(page.first_deadline, deadline);
                            page.split();
                            None
                        }
                    }
                }
                Body::Branch {
                    shift,
                    mask,
                    children,
                    ..
                } => {
                    let bit = 1 << digit(hash, *shift);
                    let at = slot(*mask, bit);
                    if *mask & bit == 0 {
                        *mask |= bit;
                        page.first_deadline = earliest(page.first_deadline, row.deadline);
                        children.insert(at, Self::one(key, hash, row));
                        None
                    } else {
                        let child = &mut children[at];
                        let old_min = child.first_deadline;
                        let previous = Self::put(child, key, hash, row);
                        let new_min = child.first_deadline;
                        page.refresh_deadline(old_min, new_min);
                        previous
                    }
                }
            }
        }

        fn get(&self, key: &[u8], hash: u64) -> Option<&Row> {
            let mut page = self;
            loop {
                match &page.body {
                    Body::Leaf(entries) => {
                        return find(entries, key, hash).ok().map(|at| &entries[at].row);
                    }
                    Body::Branch {
                        shift,
                        mask,
                        children,
                        ..
                    } => {
                        let bit = 1 << digit(hash, *shift);
                        if *mask & bit == 0 {
                            return None;
                        }
                        page = &children[slot(*mask, bit)];
                    }
                }
            }
        }

        fn is_empty(&self) -> bool {
            match &self.body {
                Body::Leaf(entries) => entries.is_empty(),
                Body::Branch { children, .. } => children.is_empty(),
            }
        }

        fn remove(root: &mut Arc<Self>, key: &[u8], hash: u64, present: bool) -> Option<Row> {
            // On the first shared page, prove the mutation exists before forking it.
            let (page, present) = if present {
                (Arc::make_mut(root), true)
            } else if let Some(page) = Arc::get_mut(root) {
                (page, false)
            } else {
                root.get(key, hash)?;
                (Arc::make_mut(root), true)
            };
            match &mut page.body {
                Body::Leaf(entries) => {
                    let at = find(entries, key, hash).ok()?;
                    let old = entries.remove(at).row;
                    if entries.capacity() > LEAF_LIMIT * 2 && entries.len() < entries.capacity() / 4
                    {
                        entries.shrink_to_fit();
                    }
                    page.refresh_deadline(old.deadline, 0);
                    Some(old)
                }
                Body::Branch {
                    shift,
                    mask,
                    children,
                    ..
                } => {
                    let bit = 1 << digit(hash, *shift);
                    if *mask & bit == 0 {
                        return None;
                    }
                    let at = slot(*mask, bit);
                    let child = &mut children[at];
                    let old_min = child.first_deadline;
                    let result = Self::remove(child, key, hash, present)?;
                    let new_min = child.first_deadline;
                    if child.is_empty() {
                        children.remove(at);
                        *mask &= !bit;
                        if children.len() == 1 {
                            *root = children.pop().unwrap();
                            return Some(result);
                        }
                    }
                    page.refresh_deadline(old_min, new_min);
                    Some(result)
                }
            }
        }

        fn patch(
            root: &mut Arc<Self>,
            key: &[u8],
            hash: u64,
            offset: usize,
            bytes: &[u8],
            checked: bool,
        ) -> bool {
            let (page, checked) = if checked {
                (Arc::make_mut(root), true)
            } else if let Some(page) = Arc::get_mut(root) {
                (page, false)
            } else {
                let Some(row) = root.get(key, hash) else {
                    return false;
                };
                if offset
                    .checked_add(bytes.len())
                    .is_none_or(|end| end > row.value.bytes().len())
                {
                    return false;
                }
                if bytes.is_empty() {
                    return true;
                }
                (Arc::make_mut(root), true)
            };
            match &mut page.body {
                Body::Leaf(entries) => find(entries, key, hash)
                    .is_ok_and(|at| entries[at].row.value.patch(offset, bytes)),
                Body::Branch {
                    shift,
                    mask,
                    children,
                    ..
                } => {
                    let bit = 1 << digit(hash, *shift);
                    *mask & bit != 0
                        && Self::patch(
                            &mut children[slot(*mask, bit)],
                            key,
                            hash,
                            offset,
                            bytes,
                            checked,
                        )
                }
            }
        }

        fn set_deadline(root: &mut Arc<Self>, key: &[u8], hash: u64, new: u64) -> bool {
            let page = Arc::make_mut(root);
            let (old_min, new_min) = match &mut page.body {
                Body::Leaf(entries) => {
                    let Ok(at) = find(entries, key, hash) else {
                        return false;
                    };
                    (std::mem::replace(&mut entries[at].row.deadline, new), new)
                }
                Body::Branch {
                    shift,
                    mask,
                    children,
                    ..
                } => {
                    let bit = 1 << digit(hash, *shift);
                    if *mask & bit == 0 {
                        return false;
                    }
                    let child = &mut children[slot(*mask, bit)];
                    let old_min = child.first_deadline;
                    if !Self::set_deadline(child, key, hash, new) {
                        return false;
                    }
                    (old_min, child.first_deadline)
                }
            };
            page.refresh_deadline(old_min, new_min);
            true
        }

        fn expire(root: &mut Arc<Self>, now: u64, budget: &mut usize) {
            if *budget == 0 || root.first_deadline == 0 || root.first_deadline > now {
                return;
            }
            let page = Arc::make_mut(root);
            let old = page.first_deadline;
            match &mut page.body {
                Body::Leaf(entries) => entries.retain(|entry| {
                    if *budget > 0 && entry.row.deadline != 0 && entry.row.deadline <= now {
                        *budget -= 1;
                        false
                    } else {
                        true
                    }
                }),
                Body::Branch { mask, children, .. } => {
                    let mut bits = *mask;
                    let mut at = 0;
                    while bits != 0 && *budget != 0 {
                        let bit = 1 << bits.trailing_zeros();
                        bits &= !bit;
                        Self::expire(&mut children[at], now, budget);
                        if children[at].is_empty() {
                            children.remove(at);
                            *mask &= !bit;
                        } else {
                            at += 1;
                        }
                    }
                    if children.len() == 1 {
                        *root = children.pop().unwrap();
                        return;
                    }
                }
            }
            page.refresh_deadline(old, 0);
        }

        fn visit(&self, callback: &mut impl FnMut(&[u8], &Row)) {
            match &self.body {
                Body::Leaf(entries) => {
                    for entry in entries {
                        callback(entry.key.bytes(), &entry.row);
                    }
                }
                Body::Branch { children, .. } => {
                    for child in children {
                        child.visit(callback);
                    }
                }
            }
        }
    }

    #[derive(Clone, Default)]
    pub(crate) struct Index {
        root: Option<Arc<Page>>,
    }

    impl Index {
        pub(crate) fn get(&self, key: &[u8], hash: u64) -> Option<&Row> {
            self.root.as_deref()?.get(key, hash)
        }

        pub(crate) fn put(&mut self, key: &[u8], hash: u64, row: Row) -> Option<Row> {
            match &mut self.root {
                Some(root) => Page::put(root, key, hash, row),
                None => {
                    self.root = Some(Page::one(key, hash, row));
                    None
                }
            }
        }

        pub(crate) fn remove(&mut self, key: &[u8], hash: u64) -> Option<Row> {
            let root = self.root.as_mut()?;
            let old = Page::remove(root, key, hash, false)?;
            if root.is_empty() {
                self.root = None;
            }
            Some(old)
        }

        pub(crate) fn patch(&mut self, key: &[u8], hash: u64, offset: usize, bytes: &[u8]) -> bool {
            self.root
                .as_mut()
                .is_some_and(|root| Page::patch(root, key, hash, offset, bytes, false))
        }

        pub(crate) fn set_deadline(&mut self, key: &[u8], hash: u64, deadline: u64) -> bool {
            self.root
                .as_mut()
                .is_some_and(|root| Page::set_deadline(root, key, hash, deadline))
        }

        pub(crate) fn expire(&mut self, now: u64, budget: usize) -> usize {
            let mut left = budget;
            if let Some(root) = &mut self.root {
                Page::expire(root, now, &mut left);
                if root.is_empty() {
                    self.root = None;
                }
            }
            budget - left
        }

        pub(crate) fn visit(&self, mut callback: impl FnMut(&[u8], &Row)) {
            if let Some(root) = &self.root {
                root.visit(&mut callback);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::collections::BTreeMap;

        fn next(state: &mut u64) -> u64 {
            *state ^= *state << 13;
            *state ^= *state >> 7;
            *state ^= *state << 17;
            *state
        }

        fn row(value: u64, deadline: u64) -> Row {
            Row {
                value: Value::from_slice(&value.to_le_bytes()),
                deadline,
            }
        }

        #[test]
        fn owned_transfer_snapshot_and_retire() {
            let mut oversized = Vec::with_capacity(1024 * 1024);
            oversized.extend_from_slice(&[3; 24]);
            assert_eq!(Value::from_vec(oversized).into_vec().capacity(), 24);
            let data = vec![7; 512 * 1024];
            let ptr = data.as_ptr();
            let value = Value::from_vec(data);
            assert_eq!(ptr, value.bytes().as_ptr());
            let mut live = Index::default();
            live.put(
                b"key",
                13,
                Row {
                    value,
                    deadline: 99,
                },
            );
            let frozen = live.clone();
            let before = live.put(b"key", 13, row(0, 0)).unwrap();
            assert_eq!(before.value.bytes().as_ptr(), ptr);
            assert_eq!(frozen.get(b"key", 13).unwrap().value.bytes().as_ptr(), ptr);
            drop(frozen);
            let retired = before.value.into_vec();
            assert_eq!(ptr, retired.as_ptr());
        }

        #[test]
        fn patch_detaches_only_shared_bytes_and_rejects_invalid_ranges() {
            let mut index = Index::default();
            let data = vec![173; 512 * 1024];
            let address = data.as_ptr();
            let end = data.len();
            for hash in 0..200_u64 {
                index.put(&hash.to_le_bytes(), hash, row(hash, 0));
            }
            index.put(
                b"payload",
                123,
                Row {
                    value: Value::from_vec(data),
                    deadline: 13,
                },
            );
            assert!(index.patch(b"payload", 123, 2, b"old"));
            assert_eq!(
                index.get(b"payload", 123).unwrap().value.bytes().as_ptr(),
                address
            );
            let frozen = index.clone();
            assert!(!index.patch(b"absent", 123, 5, b""));
            assert!(!index.patch(b"payload", 123, usize::MAX, b"xx"));
            assert!(!index.patch(b"payload", 123, end - 1, b"xx"));
            assert!(index.patch(b"payload", 123, end, b""));
            assert!(Arc::ptr_eq(
                index.root.as_ref().unwrap(),
                frozen.root.as_ref().unwrap()
            ));
            assert!(index.patch(b"payload", 123, 2, b"new"));
            let changed = index.get(b"payload", 123).unwrap();
            assert_eq!(changed.deadline, 13);
            assert_ne!(changed.value.bytes().as_ptr(), address);
            assert_eq!(&changed.value.bytes()[2..5], b"new");
            let unchanged = frozen.get(b"payload", 123).unwrap();
            assert_eq!(unchanged.value.bytes().as_ptr(), address);
            assert_eq!(&unchanged.value.bytes()[2..5], b"old");
        }

        #[test]
        fn failed_delete_does_not_detach_a_snapshot() {
            let mut live = Index::default();
            for hash in 0..128_u64 {
                live.put(&hash.to_le_bytes(), hash, row(hash, 0));
            }
            let snapshot = live.clone();
            for hash in 0..128_u64 {
                assert!(live.remove(b"absent", hash).is_none());
            }
            assert!(Arc::ptr_eq(
                live.root.as_ref().unwrap(),
                snapshot.root.as_ref().unwrap()
            ));
        }

        #[test]
        fn real_collisions_late_divergence_and_collapse() {
            let mut index = Index::default();
            for i in 0..90_u64 {
                index.put(&i.to_le_bytes(), 0, row(i, 4));
            }
            index.put(b"top", 1 << 63, row(90, 0));
            index.put(b"mid", 1 << 33, row(91, 3));
            index.put(b"low", 1, row(92, u64::MAX));
            let prior = index.clone();
            for i in 0..90_u64 {
                assert_eq!(index.remove(&i.to_le_bytes(), 0), Some(row(i, 4)));
            }
            assert!(index.set_deadline(b"mid", 1 << 33, 2));
            assert_eq!(index.expire(1, 40), 0);
            assert_eq!(index.expire(2, 40), 1);
            assert_eq!(index.expire(u64::MAX, 0), 0);
            assert_eq!(index.expire(u64::MAX, 8), 1);
            assert!(index.get(b"top", 1 << 63).is_some());
            assert_eq!(index.remove(b"top", 1 << 63), Some(row(90, 0)));
            assert!(index.root.is_none());
            let mut count = 0;
            prior.visit(|_, _| count += 1);
            assert_eq!(count, 93);
        }

        fn collect(index: &Index) -> BTreeMap<Vec<u8>, Row> {
            let mut rows = BTreeMap::new();
            index.visit(|key, row| {
                assert!(rows.insert(key.to_vec(), row.clone()).is_none());
            });
            rows
        }

        #[test]
        fn snapshots_and_bounded_expiration_match_a_reference_map() {
            let mut rng = 19;
            let mut index = Index::default();
            let mut expected: BTreeMap<Vec<u8>, Row> = BTreeMap::new();
            let mut snapshots = Vec::new();
            for turn in 0..20_000 {
                let n = next(&mut rng) % 1400;
                let key = n.to_le_bytes().to_vec();
                let hash = if n < 140 {
                    123
                } else {
                    n.wrapping_mul(0x9e3779b185ebca87) << 18
                };
                let deadline = next(&mut rng) % 19;
                match next(&mut rng) % 12 {
                    0 => assert_eq!(index.remove(&key, hash), expected.remove(&key)),
                    1 => {
                        let found = expected.get_mut(&key).map(|row| row.deadline = deadline);
                        assert_eq!(index.set_deadline(&key, hash, deadline), found.is_some());
                    }
                    2 => {
                        let now = next(&mut rng) % 20;
                        let budget = (next(&mut rng) % 12) as usize;
                        let due = expected
                            .values()
                            .filter(|r| r.deadline != 0 && r.deadline <= now)
                            .count();
                        assert_eq!(index.expire(now, budget), budget.min(due));
                        expected.retain(|k, v| {
                            let n = u64::from_le_bytes(k.as_slice().try_into().unwrap());
                            let h = if n < 140 {
                                123
                            } else {
                                n.wrapping_mul(0x9e3779b185ebca87) << 18
                            };
                            v.deadline == 0 || v.deadline > now || index.get(k, h).is_some()
                        });
                    }
                    3 => assert_eq!(index.get(&key, hash), expected.get(&key)),
                    _ => {
                        let value = row(turn, deadline);
                        assert_eq!(
                            index.put(&key, hash, value.clone()),
                            expected.insert(key, value)
                        );
                    }
                }
                if turn % 1300 == 0 {
                    assert_eq!(collect(&index), expected);
                    snapshots.push((index.clone(), expected.clone()));
                }
            }
            for (snapshot, expected) in snapshots {
                assert_eq!(collect(&snapshot), expected);
            }
        }
    }
}
#[cfg(not(feature = "hash-pages"))]
pub(crate) use radix::Index;
