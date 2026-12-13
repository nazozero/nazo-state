#[test]
fn permanent_resize_observes_one_live_owner_and_can_still_promote() -> std::io::Result<()> {
    use crate::native::Native;
    let store = ByteStore::new(1);
    store.configure_access(config(AccessMode::Lfu))?;
    let native = Native::new(&store);
    // One wide bank, first using the key tail, then its box and finally a heap owner.
    store.set(b"wide", &[1; 64]);
    let key = b"k";
    store.set(key, b"x");
    native.set_no_evict(key, true)?;
    let mut previous = 1;
    for size in [15, 16, 64, 65, 2, 0, 66, 67, 107, 4096] {
        let before = store.memory_usage();
        #[cfg(feature = "key-watch")]
        let watch = store.watch_keys(&[key])?;
        stamp(&store, key, old_word());
        let bytes = vec![9; size];
        store.update_borrowed(key, |entry| {
            let row = entry.unwrap();
            assert_eq!(row.value.len(), previous);
            assert!(row.no_evict);
            assert_eq!(row.access.unwrap().observe() as u8, 44);
            (Change::set(bytes.as_slice()), ())
        })?;
        #[cfg(feature = "key-watch")]
        assert!(!watch[0].unchanged_at(Instant::now()));
        let meta = store.key_memory(key).unwrap();
        assert!(meta.no_evict);
        assert_eq!(meta.frequency, 44);
        assert_eq!(store.memory_usage().payload_bytes, before.payload_bytes - previous + size);
        assert_eq!(store.get_owned(key).unwrap(), bytes);
        check(&store);
        previous = size;
    }
    Ok(())
}
