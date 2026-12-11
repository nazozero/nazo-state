use super::{AccessConfig, AccessMode, ByteStore, MemoryUsage};
use crate::{Change, native::Native};
use std::{
    io,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::Arc,
    time::{Duration, Instant},
};

// The table aggregate is the allocation oracle here; physically visited rows
// independently check key/payload totals. This tests publication, not an
// independent implementation of the allocator's accounting.
fn check(store: &ByteStore, base: usize, peak: &mut usize) -> MemoryUsage {
    let mut allocated = base;
    let mut payload = 0;
    let mut keys = 0;
    for shard in &store.shards {
        let table = shard.table.read();
        allocated += table.memory_usage().allocated_bytes;
        table
            .visit_rows(|(key, value, _, _)| {
                keys += 1;
                payload += key.len() + value.len();
                Ok(())
            })
            .unwrap();
    }
    let usage = store.memory_usage();
    assert_eq!(usage.allocated_bytes, allocated);
    assert_eq!(usage.payload_bytes, payload);
    assert_eq!(usage.keys, keys);
    assert!(usage.peak_bytes >= usage.allocated_bytes);
    assert!(usage.peak_bytes >= *peak);
    *peak = usage.peak_bytes;
    usage
}

fn routed_keys(store: &ByteStore, long: bool) -> Vec<Vec<u8>> {
    let mut keys = vec![None; store.shard_count()];
    for id in 0..65536 {
        let key = if long {
            format!("totals-owner:long-physical-key:{id}")
        } else {
            format!("o{id}")
        }
        .into_bytes();
        let (_, shard) = store.write_route(&key);
        keys[shard].get_or_insert(key);
        if keys.iter().all(Option::is_some) {
            return keys.into_iter().map(Option::unwrap).collect();
        }
    }
    panic!("bounded key search did not cover every shard");
}

#[test]
fn totals_owner_publications_remain_local_across_writes_errors_and_unwind() {
    let first = ByteStore::new(4);
    let second = ByteStore::new(8);
    let first_owner = Arc::downgrade(&first.totals);
    let second_owner = Arc::downgrade(&second.totals);
    let first_base = first.memory_usage().allocated_bytes;
    let second_base = second.memory_usage().allocated_bytes;
    let (mut first_peak, mut second_peak) = (0, 0);
    check(&first, first_base, &mut first_peak);
    check(&second, second_base, &mut second_peak);

    let mut first_keys = routed_keys(&first, false);
    first_keys.extend(routed_keys(&first, true));
    let mut second_keys = routed_keys(&second, false);
    second_keys.extend(routed_keys(&second, true));
    for length in [8, 512, 8192] {
        for key in &first_keys {
            let untouched = second.memory_usage();
            first.put(key, &vec![3; length], None).unwrap();
            check(&first, first_base, &mut first_peak);
            assert_eq!(second.memory_usage(), untouched);
        }
        for key in &second_keys {
            let untouched = first.memory_usage();
            second.insert_bytes(key, vec![7; length]);
            check(&second, second_base, &mut second_peak);
            assert_eq!(first.memory_usage(), untouched);
        }
    }
    let untouched = second.memory_usage();
    first
        .configure_access(AccessConfig {
            mode: AccessMode::Lru,
            ..Default::default()
        })
        .unwrap();
    check(&first, first_base, &mut first_peak);
    for key in &first_keys {
        first
            .update_borrowed(key, |_| (Change::set(b"short".as_slice()), ()))
            .unwrap();
        check(&first, first_base, &mut first_peak);
    }
    assert_eq!(
        Native::new(&first)
            .set_no_evict(&first_keys[0], true)
            .unwrap(),
        Some(true)
    );
    check(&first, first_base, &mut first_peak);
    first
        .transaction(
            [first_keys[0].as_slice(), first_keys[1].as_slice()],
            |rows| {
                assert!(rows.iter().all(Option::is_some));
                ([Change::set(vec![11; 1024]), Change::Delete], ())
            },
        )
        .unwrap();
    check(&first, first_base, &mut first_peak);
    assert_eq!(
        Native::new(&first).no_evict(&first_keys[0]).unwrap(),
        Some(true)
    );
    assert!(first.get_owned(&first_keys[1]).is_none());

    let key = &first_keys[2];
    let value = first.get_owned(key).unwrap();
    let before = first.memory_usage();
    first.update(key, |_| (Change::Keep, ())).unwrap();
    let rejected: io::Result<Option<Vec<u8>>> =
        first.try_take(key, |_| Err(io::Error::other("reject before publication")));
    assert!(rejected.is_err());
    let panicked = catch_unwind(AssertUnwindSafe(|| {
        let _ = first.update::<()>(key, |_| panic!("user callback before publication"));
    }));
    assert!(panicked.is_err());
    assert_eq!(first.get_owned(key), Some(value));
    assert_eq!(first.memory_usage(), before);
    assert!(
        first
            .shards
            .iter()
            .all(|shard| shard.table.try_read().is_some())
    );
    check(&first, first_base, &mut first_peak);
    assert_eq!(second.memory_usage(), untouched);

    let expired = Instant::now() - Duration::from_millis(1);
    for key in &first_keys {
        first.put(key, b"expired", Some(expired)).unwrap();
        check(&first, first_base, &mut first_peak);
    }
    first.sweep_budget(first.shard_count());
    let empty = check(&first, first_base, &mut first_peak);
    assert_eq!((empty.keys, empty.payload_bytes), (0, 0));
    first.configure_access(AccessConfig::default()).unwrap();
    first.shrink_to_fit();
    check(&first, first_base, &mut first_peak);
    assert_eq!(second.memory_usage(), untouched);
    drop(first);
    assert!(first_owner.upgrade().is_none());
    check(&second, second_base, &mut second_peak);
    for key in &second_keys {
        second.delete(key).unwrap();
        check(&second, second_base, &mut second_peak);
    }
    second.shrink_to_fit();
    let empty = check(&second, second_base, &mut second_peak);
    assert_eq!((empty.keys, empty.payload_bytes), (0, 0));
    drop(second);
    assert!(second_owner.upgrade().is_none());
}

#[cfg(feature = "persistence")]
#[test]
fn totals_owner_exclusive_restore_publishes_every_edit_and_rejects_bad_preimages() {
    fn row(store: &ByteStore, key: &[u8], value: &[u8], at: Option<Instant>, protected: bool) {
        store.read_entry(key, |entry| {
            let entry = entry.unwrap();
            assert_eq!(entry.value, value);
            assert_eq!(entry.expires_at, at);
            assert_eq!(entry.no_evict, protected);
        });
    }

    let mut store = ByteStore::new(8);
    let base = store.memory_usage().allocated_bytes;
    let mut peak = 0;
    let now = Instant::now();
    let later = now + Duration::from_secs(7200);
    let sooner = now + Duration::from_secs(3600);
    check(&store, base, &mut peak);
    for (key, length) in [
        (b"small".as_slice(), 8),
        (b"heap".as_slice(), 512),
        (b"totals-owner:long-restore-key".as_slice(), 8192),
    ] {
        let mut expected = vec![5; length];
        store.restore(key, Some(&expected), None);
        check(&store, base, &mut peak);
        store.restore_no_evict(key, true).unwrap();
        check(&store, base, &mut peak);
        store.restore_field(key, 1, b"XY", None, now).unwrap();
        expected[1..3].copy_from_slice(b"XY");
        check(&store, base, &mut peak);
        let suffix = vec![9; length + 17];
        store
            .restore_suffix(key, expected.len(), 3, &suffix, None, now)
            .unwrap();
        expected.truncate(3);
        expected.extend_from_slice(&suffix);
        row(&store, key, &expected, None, true);
        check(&store, base, &mut peak);
        store.restore_deadline(key, later, now).unwrap();
        check(&store, base, &mut peak);
        store.restore_deadline(key, sooner, now).unwrap();
        row(&store, key, &expected, Some(sooner), true);
        check(&store, base, &mut peak);

        let before = store.memory_usage();
        for error in [
            store.restore_deadline(key, later, now).unwrap_err(),
            store.restore_field(key, 0, b"bad", None, now).unwrap_err(),
            store
                .restore_field(key, expected.len(), b"x", Some(sooner), now)
                .unwrap_err(),
            store
                .restore_suffix(key, expected.len() + 1, 0, b"bad", Some(sooner), now)
                .unwrap_err(),
            store
                .restore_suffix(
                    key,
                    expected.len(),
                    expected.len() + 1,
                    b"bad",
                    Some(sooner),
                    now,
                )
                .unwrap_err(),
            store
                .restore_renewal(key, expected.len() + 1, Some(Some(later)), now)
                .unwrap_err(),
        ] {
            assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        }
        assert_eq!(store.memory_usage(), before);
        row(&store, key, &expected, Some(sooner), true);
        check(&store, base, &mut peak);
        assert!(
            store
                .restore_renewal(key, expected.len(), Some(Some(later)), now)
                .unwrap()
        );
        row(&store, key, &expected, Some(later), true);
        check(&store, base, &mut peak);
        assert!(
            store
                .restore_renewal(key, expected.len(), Some(None), now)
                .unwrap()
        );
        row(&store, key, &expected, None, true);
        check(&store, base, &mut peak);
        assert!(
            store
                .restore_renewal(key, expected.len(), None, now)
                .unwrap()
        );
        assert!(store.get_owned(key).is_none());
        check(&store, base, &mut peak);
        store.restore(key, Some(&expected), None);
        row(&store, key, &expected, None, false);
        check(&store, base, &mut peak);
        store.restore(key, None, None);
        check(&store, base, &mut peak);
    }
    let before = store.memory_usage();
    assert_eq!(
        store.restore_no_evict(b"missing", true).unwrap_err().kind(),
        io::ErrorKind::InvalidData
    );
    assert!(
        !store
            .restore_renewal(b"missing", 0, Some(None), now)
            .unwrap()
    );
    assert_eq!(store.memory_usage(), before);
    let empty = check(&store, base, &mut peak);
    assert_eq!((empty.keys, empty.payload_bytes), (0, 0));
}
