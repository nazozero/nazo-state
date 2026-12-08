//! One open-addressed table per shard. Slot fingerprints live in the table;
//! the hash is recomputed from the stored key only for resizing. Captures
//! retain a shard table, so the first dirty write may copy its entire extent.
use super::{Entry, RandomState, Row, hash, record::Record};
use hashbrown::{HashTable, hash_table::Entry as Bucket};
use std::sync::Arc;

#[derive(Clone, Default)]
struct Table {
    entries: HashTable<Record>,
    first: u64,
}
impl Table {
    fn note(&mut self, old: u64, new: u64) {
        if old != 0 && old == self.first && (new == 0 || new > old) {
            self.first = self
                .entries
                .iter()
                .map(|r| r.view().deadline)
                .filter(|&d| d != 0)
                .min()
                .unwrap_or(0);
        } else if new != 0 && (self.first == 0 || new < self.first) {
            self.first = new;
        }
    }
    fn trim(&mut self, seed: &RandomState) {
        if self.entries.capacity() >= 64 && self.entries.len() < self.entries.capacity() / 4 {
            self.entries.shrink_to_fit(|r| hash(seed, r.key()));
        }
    }
}
#[cfg(not(feature = "owned-root"))]
#[derive(Clone, Default)]
struct Root(Option<Arc<Table>>);
#[cfg(not(feature = "owned-root"))]
impl Root {
    fn read(&self) -> Option<&Table> {
        self.0.as_deref()
    }
    fn write(&mut self) -> &mut Table {
        Arc::make_mut(self.0.get_or_insert_with(Arc::default))
    }
    fn shared(&self) -> bool {
        self.0.as_ref().is_some_and(|r| Arc::strong_count(r) > 1)
    }
}

#[cfg(feature = "owned-root")]
#[derive(Clone)]
enum Root {
    Owned(Table),
    Frozen(Arc<Table>),
}
#[cfg(feature = "owned-root")]
impl Default for Root {
    fn default() -> Self {
        Self::Owned(Table::default())
    }
}
#[cfg(feature = "owned-root")]
impl Root {
    fn read(&self) -> Option<&Table> {
        Some(match self {
            Self::Owned(t) => t,
            Self::Frozen(t) => t,
        })
    }
    fn shared(&self) -> bool {
        matches!(self,Self::Frozen(r) if Arc::strong_count(r)>1)
    }
    fn write(&mut self) -> &mut Table {
        if let Self::Frozen(_) = self {
            let Self::Frozen(previous) = std::mem::take(self) else {
                unreachable!()
            };
            *self = Self::Owned(Arc::unwrap_or_clone(previous));
        }
        match self {
            Self::Owned(t) => t,
            Self::Frozen(_) => unreachable!(),
        }
    }
    fn freeze(&mut self) -> Self {
        if let Self::Owned(t) = self {
            if t.entries.is_empty() {
                return Self::default();
            }
            *self = Self::Frozen(Arc::new(std::mem::take(t)));
        }
        self.clone()
    }
}
#[derive(Clone)]
pub(crate) struct Index {
    root: Root,
    seed: RandomState,
}
impl Index {
    pub(crate) fn new(seed: &RandomState) -> Self {
        Self {
            root: Root::default(),
            seed: seed.clone(),
        }
    }

    #[cfg(feature = "owned-root")]
    pub(crate) fn freeze(&mut self) -> Self {
        Self {
            root: self.root.freeze(),
            seed: self.seed.clone(),
        }
    }

    pub(crate) fn peek(&self, key: &[u8], h: u64) -> Option<Entry<'_>> {
        self.root
            .read()?
            .entries
            .find(h, |r| r.key() == key)
            .map(Record::view)
    }
    #[cfg(not(feature = "extent-cells"))]
    pub(crate) fn put(&mut self, key: &[u8], h: u64, row: Row) -> Option<Row> {
        self.put_input(key, h, super::record::Input::Ready(row.value), row.deadline)
    }
    pub(crate) fn put_input(
        &mut self,
        key: &[u8],
        h: u64,
        input: super::record::Input<'_>,
        new: u64,
    ) -> Option<Row> {
        let table = self.root.write();
        let (old, retired) =
            match table
                .entries
                .entry(h, |r| r.key() == key, |r| hash(&self.seed, r.key()))
            {
                Bucket::Vacant(e) => {
                    e.insert(Record::from_input(key, input, new));
                    (0, None)
                }
                Bucket::Occupied(mut e) => {
                    let old = e.get().view().deadline;
                    (old, e.get_mut().replace_input(input, new))
                }
            };
        table.note(old, new);
        retired
    }
    pub(crate) fn remove(&mut self, key: &[u8], h: u64) -> Option<Row> {
        let existing = self.root.read()?;
        if self.root.shared() && existing.entries.find(h, |r| r.key() == key).is_none() {
            return None;
        }
        let t = self.root.write();
        let (r, _) = t.entries.find_entry(h, |r| r.key() == key).ok()?.remove();
        let row = r.retire();
        if t.entries.is_empty() {
            self.root = Root::default();
        } else {
            t.note(row.deadline, 0);
            t.trim(&self.seed);
        }
        Some(row)
    }
    pub(crate) fn patch(&mut self, key: &[u8], h: u64, offset: usize, bytes: &[u8]) -> bool {
        self.root
            .write()
            .entries
            .find_mut(h, |r| r.key() == key)
            .is_some_and(|r| r.patch(offset, bytes))
    }
    pub(crate) fn set_deadline(&mut self, key: &[u8], h: u64, at: u64) -> bool {
        let table = self.root.write();
        let Some(r) = table.entries.find_mut(h, |r| r.key() == key) else {
            return false;
        };
        let old = r.view().deadline;
        r.set_deadline(at);
        table.note(old, at);
        true
    }
    pub(crate) fn scan(&self, mut visit: impl FnMut(&[u8], Entry<'_>)) {
        if let Some(table) = self.root.read() {
            for r in &table.entries {
                visit(r.key(), r.view());
            }
        }
    }
    pub(crate) fn expire(&mut self, now: u64, limit: usize) -> usize {
        let Some(root) = self.root.read() else {
            return 0;
        };
        if limit == 0 || root.first == 0 || root.first > now {
            return 0;
        }
        let t = self.root.write();
        let mut removed = 0;
        t.entries.retain(|r| {
            let d = r.view().deadline;
            if removed < limit && d != 0 && d <= now {
                removed += 1;
                false
            } else {
                true
            }
        });
        if t.entries.is_empty() {
            self.root = Root::default();
        } else {
            t.note(t.first, 0);
            t.trim(&self.seed);
        }
        removed
    }
}
