use nazo_state::ByteStore;
use std::time::{Duration, Instant};

fn main() {
    let db = ByteStore::new(1);
    let until = Instant::now() + Duration::from_secs(3600);
    let later = until + Duration::from_secs(1);
    let count: u64 = (1 << 20) + 3;
    let value = [0xab; 64];
    for i in 0..count {
        let key = i.to_le_bytes();
        db.set(&key, &value);
        assert!(db.expire(&key, Some(until)).unwrap());
    }
    for i in 0..count {
        assert_eq!(db.expiration(&i.to_le_bytes()), Some(Some(until)));
    }
    for i in [0, count - 7, count - 6, count - 5, count - 4, count - 3, count - 2, count - 1] {
        let key = i.to_le_bytes();
        assert!(db.expire(&key, Some(later)).unwrap());
        assert_eq!(db.expiration(&key), Some(Some(later)));
        assert!(db.expire(&key, None).unwrap());
        assert_eq!(db.expiration(&key), Some(None));
        assert_eq!(db.take(&key).as_deref(), Some(value.as_slice()));
        assert!(!db.contains_key(&key));
    }
    println!("OK {count} coexisting 64-byte rows with exact deadlines in one shard; renewed, persisted and taken across the inline handle limit");
}
