use super::*;
use std::{cell::Cell, collections::BTreeSet, time::Duration};

#[test]
fn replay_scope_borrows_expired_rows_in_every_layout_without_changing_normal_reads() {
    let store = ByteStore::new(4);
    let deadline = Instant::now() - Duration::from_secs(1);
    let values = [
        (b"short".to_vec(), b"value".to_vec()),
        (b"heap".to_vec(), vec![7; 256]),
        (
            b"long-key-larger-than-the-inline-key-width".to_vec(),
            b"long".to_vec(),
        ),
    ];
    for (key, value) in &values {
        store.put(key, value, Some(deadline)).unwrap();
    }
    store.set(b"live", b"kept");
    store
        .transaction_scope(|read| {
            for (key, _) in &values {
                assert!(read.entry(key).is_none());
                assert!(read.expired(key));
            }
            let mut seen = Vec::new();
            read.visit(&mut |key, _| {
                seen.push(key.to_vec());
                Ok(())
            })?;
            assert_eq!(seen, [b"live".to_vec()]);
            let mut retained = BTreeSet::new();
            read.visit_stored_keys(&mut |key| {
                retained.insert(key.to_vec());
                Ok(())
            })?;
            assert_eq!(retained.len(), 4);
            assert!(values.iter().all(|(key, _)| retained.contains(key)));
            assert!(read.expired(&values[0].0));
            Ok((vec![], ()))
        })
        .unwrap();
    let published = Cell::new(false);
    let rejected = store.transaction_scope_mode_after(
        true,
        |read| {
            let mut seen = BTreeSet::new();
            read.visit(&mut |key, _| {
                seen.insert(key.to_vec());
                Ok(())
            })?;
            assert_eq!(seen.len(), 4);
            for (key, value) in &values {
                let (entry, expired) = read.observed_entry(key);
                let entry = entry.unwrap();
                assert_eq!(entry.value, value);
                assert_eq!(entry.expires_at, Some(deadline));
                assert!(!expired);
            }
            Ok((
                values
                    .iter()
                    .map(|(key, _)| (key.clone(), TransactionEdit::Expiration(None)))
                    .collect(),
                (),
            ))
        },
        |read, _| {
            assert!(read.entry(&values[0].0).is_some());
            Err(io::Error::other("reject replay commit"))
        },
        || published.set(true),
    );
    assert!(rejected.is_err());
    assert!(!published.get());
    assert_eq!(store.resident_len(), 4);
    store
        .transaction_replay_scope_with_publish(
            |read| {
                for (key, value) in &values {
                    assert_eq!(read.entry(key).unwrap().value, value);
                }
                Ok((
                    values
                        .iter()
                        .map(|(key, _)| (key.clone(), TransactionEdit::Expiration(None)))
                        .collect(),
                    (),
                ))
            },
            || {
                assert!(
                    store
                        .shards
                        .iter()
                        .all(|shard| shard.table.try_read().is_none())
                );
                published.set(true);
            },
        )
        .unwrap();
    assert!(published.get());
    for (key, value) in &values {
        store.read_entry(key, |entry| {
            let entry = entry.unwrap();
            assert_eq!(entry.value, value);
            assert_eq!(entry.expires_at, None);
        });
    }
}

#[test]
fn physical_predicates_short_circuit_and_entries_keep_all_bucket_metadata() -> io::Result<()> {
    use crate::{AccessConfig, AccessMode, AccessNoTouch};
    let store = ByteStore::new(4);
    store.configure_access(AccessConfig {
        mode: AccessMode::Lfu,
        lfu_log_factor: 0,
        lfu_decay_minutes: 0,
    })?;
    store.set(b"short", b"value");
    store.set(b"heap", &[1; 8192]);
    store.put(
        b"a long packed key that exceeds compact capacity",
        b"later",
        Some(Instant::now() + Duration::from_secs(3600)),
    )?;
    store.put(b"expired", &[4; 100], Some(Instant::now()))?;
    #[cfg(feature = "vector")]
    crate::native::Native::new(&store).vadd(b"vec", b"a", &[1.; 128])?;
    store.transaction_scope(|read| {
        let mut visited = 0;
        assert!(read.any_stored_key(&mut |_| {
            visited += 1;
            true
        })?);
        assert_eq!(visited, 1);
        assert!(read.any_stored_key(&mut |key| key == b"expired")?);
        let mut total = 0;
        assert!(!read.any_stored_key(&mut |_| {
            total += 1;
            false
        })?);
        assert_eq!(total, 4 + usize::from(cfg!(feature = "vector")));
        let _silent = AccessNoTouch::enter();
        let mut visible = 0;
        read.visit(&mut |key, row| {
            let expected = read.entry(key).unwrap();
            assert_eq!(row.value, expected.value);
            assert_eq!(row.expires_at, expected.expires_at);
            assert_eq!(row.allocated_bytes, expected.allocated_bytes);
            assert_eq!(row.no_evict, expected.no_evict);
            assert_eq!(row.access_word, expected.access_word);
            assert_eq!(
                row.access.map(|a| a.word()),
                expected.access.map(|a| a.word())
            );
            visible += 1;
            Ok(())
        })?;
        assert_eq!(visible, total - 1);
        Ok((vec![], ()))
    })
}
