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

pub(super) fn fits(key: usize, bytes: usize) -> bool {
    key <= EXTENT_MAX - DEADLINE && bytes <= EXTENT_MAX - DEADLINE - key
}

pub(super) fn pack(key: &[u8], bytes: &[u8], deadline: u64) -> Option<super::Record> {
    if !fits(key.len(), bytes.len()) {
        return None;
    }
    let start = DEADLINE + key.len();
    // Initialize the sized slice once, then copy contiguous runs.
    let mut data = std::iter::repeat_n(0u8, start + bytes.len()).collect::<Arc<[u8]>>();
    let target = Arc::get_mut(&mut data).expect("fresh extent has one owner");
    target[..DEADLINE].copy_from_slice(&deadline.to_le_bytes());
    target[DEADLINE..start].copy_from_slice(key);
    target[start..].copy_from_slice(bytes);
    Some(super::Record::Extent {
        data,
        split: encode_split(start, deadline),
    })
}

fn encode_split(start: usize, deadline: u64) -> u16 {
    start as u16 | if deadline != 0 { EXPIRING } else { 0 }
}

fn start(split: u16) -> usize {
    (split & !EXPIRING) as usize
}

fn deadline(data: &[u8], split: u16) -> u64 {
    if split & EXPIRING == 0 {
        0
    } else {
        u64::from_le_bytes(data[..DEADLINE].try_into().unwrap())
    }
}

pub(super) fn key(data: &[u8], split: u16) -> &[u8] {
    &data[DEADLINE..start(split)]
}

pub(super) fn view(data: &[u8], split: u16) -> Entry<'_> {
    Entry {
        value: &data[start(split)..],
        deadline: deadline(data, split),
    }
}

pub(super) fn overwrite(
    data: &mut Arc<[u8]>,
    split: &mut u16,
    bytes: &[u8],
    deadline: u64,
) -> bool {
    let start = start(*split);
    if data.len() - start != bytes.len() {
        return false;
    }
    let Some(data) = Arc::get_mut(data) else {
        return false;
    };
    data[start..].copy_from_slice(bytes);
    if deadline != 0 {
        data[..DEADLINE].copy_from_slice(&deadline.to_le_bytes());
    }
    *split = encode_split(start, deadline);
    true
}

pub(super) fn set_deadline(data: &mut Arc<[u8]>, split: &mut u16, deadline: u64) {
    if deadline != 0 {
        Arc::make_mut(data)[..DEADLINE].copy_from_slice(&deadline.to_le_bytes());
    }
    *split = encode_split(start(*split), deadline);
}

pub(super) fn patch(data: &mut Arc<[u8]>, split: u16, offset: usize, bytes: &[u8]) -> bool {
    let start = start(split);
    let len = data.len() - start;
    if offset > len || bytes.len() > len - offset {
        return false;
    }
    if !bytes.is_empty() {
        Arc::make_mut(data)[start + offset..start + offset + bytes.len()].copy_from_slice(bytes);
    }
    true
}

pub(super) fn retire(data: Arc<[u8]>, split: u16, extracted: bool) -> Row {
    let deadline = deadline(&data, split);
    let start = start(split);
    // Keep a long key allocation out of a tiny caller-owned result. An
    // unobserved retirement can defer dropping its owner until after unlock.
    let value = if extracted && start > data.len() - start {
        Value::from_slice(&data[start..])
    } else {
        Value::from_extent(data, start as u16)
    };
    Row { value, deadline }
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
