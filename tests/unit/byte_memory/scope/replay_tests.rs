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
