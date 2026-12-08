//! A bounded contiguous allocation. The fixed deadline word lets an exclusive
//! record change expiry or replace an equal-length payload in place.
use crate::{
    Entry,
    index::{Row, Value},
};
use std::sync::Arc;

const EXTENT_MAX: usize = 4096;
const DEADLINE: usize = 8;
const EXPIRING: u16 = 1 << 15;

#[derive(Clone)]
pub(crate) struct Extent {
    data: Arc<[u8]>,
    // Low bits are the end of the key. The high bit marks a live deadline word.
    split: u16,
}

impl Extent {
    pub(super) fn fits(key: usize, bytes: usize) -> bool {
        key <= EXTENT_MAX - DEADLINE && bytes <= EXTENT_MAX - DEADLINE - key
    }
    pub(super) fn new(key: &[u8], bytes: &[u8], deadline: u64) -> Option<Self> {
        if !Self::fits(key.len(), bytes.len()) {
            return None;
        }
        let start = DEADLINE + key.len();
        // Initialize the sized slice once, then copy contiguous runs. Chaining
        // three iterators also allocates once, but emits a per-byte source switch.
        let mut data = std::iter::repeat_n(0u8, start + bytes.len()).collect::<Arc<[u8]>>();
        let target = Arc::get_mut(&mut data).expect("fresh extent has one owner");
        target[..DEADLINE].copy_from_slice(&deadline.to_le_bytes());
        target[DEADLINE..start].copy_from_slice(key);
        target[start..].copy_from_slice(bytes);
        Some(Self {
            data,
            split: start as u16 | if deadline != 0 { EXPIRING } else { 0 },
        })
    }
    fn start(&self) -> usize {
        (self.split & !EXPIRING) as usize
    }
    fn deadline(&self) -> u64 {
        if self.split & EXPIRING == 0 {
            0
        } else {
            u64::from_le_bytes(self.data[..DEADLINE].try_into().unwrap())
        }
    }
    pub(super) fn key(&self) -> &[u8] {
        &self.data[DEADLINE..self.start()]
    }
    pub(super) fn view(&self) -> Entry<'_> {
        Entry {
            value: &self.data[self.start()..],
            deadline: self.deadline(),
        }
    }
    pub(super) fn overwrite(&mut self, bytes: &[u8], deadline: u64) -> bool {
        let start = self.start();
        if self.data.len() - start != bytes.len() {
            return false;
        }
        let Some(data) = Arc::get_mut(&mut self.data) else {
            return false;
        };
        data[start..].copy_from_slice(bytes);
        if deadline != 0 {
            data[..DEADLINE].copy_from_slice(&deadline.to_le_bytes());
        }
        self.split = start as u16 | if deadline != 0 { EXPIRING } else { 0 };
        true
    }
    pub(super) fn set_deadline(&mut self, deadline: u64) {
        let start = self.start();
        if deadline != 0 {
            Arc::make_mut(&mut self.data)[..DEADLINE].copy_from_slice(&deadline.to_le_bytes());
        }
        self.split = start as u16 | if deadline != 0 { EXPIRING } else { 0 };
    }
    pub(super) fn patch(&mut self, offset: usize, bytes: &[u8]) -> bool {
        let start = self.start();
        let len = self.data.len() - start;
        if offset > len || bytes.len() > len - offset {
            return false;
        }
        if !bytes.is_empty() {
            Arc::make_mut(&mut self.data)[start + offset..start + offset + bytes.len()]
                .copy_from_slice(bytes);
        }
        true
    }
    pub(super) fn retire(self, extracted: bool) -> Row {
        let deadline = self.deadline();
        let start = self.start() as u16;
        Row {
            deadline,
            // A caller may retain a tiny extracted value indefinitely. Do not
            // tie a long key's allocation to that value. Unobserved retirements
            // keep the owner for destruction outside the writer lock.
            value: if extracted && usize::from(start) > self.data.len() - usize::from(start) {
                Value::from_slice(&self.data[usize::from(start)..])
            } else {
                Value::from_extent(self.data, start)
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Edit, Engine};

    #[test]
    fn exact_extent_limit_heap_take_and_tiny_results() {
        let db = Engine::with_shards(1);
        let key = [9; 32];
        let n = EXTENT_MAX - DEADLINE - key.len();
        for size in [n, n + 1, 512 * 1024] {
            let source = vec![11; size];
            let origin = source.as_ptr() as usize;
            db.put(&key, source, 0).unwrap();
            let saved = db.read(&key, |v| v.unwrap().as_ptr() as usize).unwrap();
            if size <= n {
                assert_ne!(saved, origin);
            } else {
                assert_eq!(saved, origin);
            }
            db.update(&key, |_| Ok((Edit::Deadline(u64::MAX), ())))
                .unwrap();
            let taken = db.remove(&key).unwrap().unwrap();
            assert_eq!(taken.bytes().as_ptr() as usize, saved);
            let owned = taken.into_vec();
            if size > n {
                assert_eq!(owned.as_ptr() as usize, origin);
            }
            assert_eq!(owned, vec![11; size]);
        }

        let key = vec![2; 4000];
        db.put_bytes(&key, b"z", 0).unwrap();
        let from_db = db.read(&key, |v| v.unwrap().as_ptr() as usize).unwrap();
        let tiny = db.remove(&key).unwrap().unwrap();
        assert_ne!(tiny.bytes().as_ptr() as usize, from_db);
        assert_eq!(tiny, Value::from_slice(b"z"));
    }

    #[test]
    fn same_extent_overwrite_is_in_place_until_a_snapshot_observes_it() {
        let db = Engine::with_shards(1);
        let k = b"a-variable-length-key";
        db.put_bytes(k, &[1; 192], 0).unwrap();
        let address = db.read(k, |v| v.unwrap().as_ptr() as usize).unwrap();
        db.put_bytes(k, &[2; 192], u64::MAX).unwrap();
        assert_eq!(
            address,
            db.read(k, |v| v.unwrap().as_ptr() as usize).unwrap()
        );
        let frozen = db.snapshot().unwrap();
        db.update(k, |_| Ok((Edit::Deadline(0), ()))).unwrap();
        let mut removed = db.remove(k).unwrap().unwrap();
        assert_eq!(removed.bytes().as_ptr() as usize, address);
        assert!(removed.patch(4, b"new"));
        assert_eq!(&removed.bytes()[4..7], b"new");
        frozen.read(k, |v| assert_eq!(v.unwrap(), &[2; 192]));
    }
}
