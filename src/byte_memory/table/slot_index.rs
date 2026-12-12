//! The snapshot directory already owns each key. A long key in the physical
//! index can share that allocation while its dense position stays inline.
use super::{HashBytes, LongStorage, RandomState, Row, SHORT_KEY, Storage, Table};
use std::sync::Arc;

pub(crate) struct SharedSlot {
    key: Arc<[u8]>,
    position: [u8; size_of::<usize>()],
}

impl Storage for SharedSlot {
    fn new(key: &[u8], value: &[u8]) -> Self {
        Self {
            key: Arc::from(key),
            position: value.try_into().expect("physical slot width"),
        }
    }
    fn key(&self) -> &[u8] {
        &self.key
    }
    fn value(&self) -> &[u8] {
        &self.position
    }
    fn value_mut(&mut self) -> &mut [u8] {
        &mut self.position
    }
}

// The scan positions have no deadlines. This zero-sized field removes an
// otherwise unused Option<Instant> from every snapshot index bucket.
impl super::StoredDeadline for () {
    fn store(deadline: Option<std::time::Instant>) -> Self {
        assert!(deadline.is_none());
    }
    fn get(self) -> Option<std::time::Instant> {
        None
    }
}

impl LongStorage for SharedSlot {
    type Deadline = ();
    fn retire(self) -> Option<Vec<u8>> {
        None
    }
}

impl Table<SharedSlot> {
    pub(in crate::byte_memory) fn insert_slot(
        &mut self,
        hasher: &RandomState,
        hash: u64,
        key: &Arc<[u8]>,
        slot: usize,
    ) {
        let position = slot.to_le_bytes();
        if key.len() <= SHORT_KEY {
            self.put(hasher, hash, None, key, &position, None);
        } else {
            let row = Row {
                body: SharedSlot {
                    key: Arc::clone(key),
                    position,
                },
                expires_at: (),
            };
            let body = row.body.footprint();
            super::access::insert(
                &mut self.long.rows,
                &mut self.long.access,
                &mut self.long.allocated.allocated,
                hash,
                row,
                |row| hasher.hash_bytes(row.body.key()),
            );
            self.long.allocated += body;
        }
    }
}
