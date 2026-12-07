use nazo_state::ByteStore;
use std::time::{Duration, Instant};

#[test]
fn compact_refill_after_empty_shrink_uses_a_fresh_value_layout() {
    let recovered = ByteStore::new(1);
    let fresh = ByteStore::new(1);
    let at = Instant::now() + Duration::from_secs(3600);
    recovered.set(b"old", &[6; 100]);
    assert!(recovered.expire(b"old", Some(at)).unwrap());
    assert!(recovered.delete(b"old").unwrap());
    recovered.shrink_to_fit();

    for i in 0..32_u64 {
        let key = i.to_le_bytes();
        let deadline = Some(at + Duration::from_nanos(i));
        for store in [&recovered, &fresh] {
            store.put(&key, &key, deadline).unwrap();
            assert_eq!(store.expiration(&key), Some(deadline));
        }
    }
    for i in 0..32_u64 {
        let key = i.to_le_bytes();
        let old = recovered.take(&key).unwrap();
        let reference = fresh.take(&key).unwrap();
        assert_eq!(old, key);
        assert_eq!(old, reference);
        // Both arms use the same allocator and the same successful take contract.
        assert_eq!(old.capacity(), reference.capacity());
    }
}

#[test]
fn compact_shrink_with_a_surviving_wide_row_preserves_its_owner_and_deadline() {
    let store = ByteStore::new(1);
    let at = Instant::now() + Duration::from_secs(3600);
    store.set(b"old", &[6; 100]);
    assert!(store.expire(b"old", Some(at)).unwrap());
    let address = store.read(b"old", |value| value.unwrap().as_ptr() as usize);
    store.shrink_to_fit();
    assert_eq!(store.expiration(b"old"), Some(Some(at)));
    let value = store.take(b"old").unwrap();
    assert_eq!(value.as_ptr() as usize, address);
    assert_eq!(value, [6; 100]);
}
