// Copy to tests/hit_boundaries.rs in an isolated checkout before running cargo test.
use nazo_state::ByteStore;
use std::time::{Duration, Instant};

#[test]
fn exact_eight_byte_key_and_nonuniform_values_keep_the_same_logical_rows() {
    let db = ByteStore::new(1);
    let k = b"12345678";
    let future = Instant::now() + Duration::from_secs(10);
    for n in [0, 1, 7, 8, 9, 12, 13, 64, 128, 1024] {
        let value = vec![n as u8; n];
        db.put(k, &value, None).unwrap();
        assert_eq!(db.get_owned(k), Some(value.clone()));
        db.put(k, &value, Some(future)).unwrap();
        assert_eq!(db.get_owned(k), Some(value.clone()));
        db.put(k, &value, Some(Instant::now())).unwrap();
        assert_eq!(db.get_owned(k), None);
        assert_eq!(db.remove(k), None);
    }
    db.set(k, b"original");
    db.set(b"12345678\0", b"same prefix");
    db.set(b"1234567", b"shorter");
    for (key, want) in [
        (k.as_slice(), b"original".as_slice()),
        (b"12345678\0", b"same prefix"),
        (b"1234567", b"shorter"),
    ] {
        assert_eq!(db.get_owned(key).as_deref(), Some(want));
    }
}
