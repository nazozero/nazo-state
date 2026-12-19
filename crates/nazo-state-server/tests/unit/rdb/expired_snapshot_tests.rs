use super::*;

#[test]
fn incoming_snapshot_keeps_expired_predecessors_until_authoritative_delete() {
    let store = nazo_state::ByteStore::new(4);
    crate::engine::Engine::set_replica_mode(&store, true);
    let mut raw = b"REDIS0017".to_vec();
    raw.push(252);
    let expired_ms = std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        - 1000;
    raw.extend_from_slice(&expired_ms.to_le_bytes());
    raw.push(0);
    string_out(&mut raw, b"delayed");
    string_out(&mut raw, b"7");
    raw.push(255);
    raw.extend_from_slice(&crc64(&raw).to_le_bytes());
    install(&store, &raw, Default::default(), || {}).unwrap();
    let key = DatabaseId(0).with_key(b"delayed", <[u8]>::to_vec);
    store
        .transaction_replay_scope_with_publish(
            |read| {
                let entry = read.entry(&key).unwrap();
                assert_eq!(entry.value, b"7");
                assert!(entry.expires_at.is_some_and(|at| at < read.command_time()));
                assert!(!read.expired(&key));
                Ok((vec![], ()))
            },
            || {},
        )
        .unwrap();
    store
        .transaction_scope(|read| {
            assert!(read.entry(&key).is_none());
            Ok((vec![], ()))
        })
        .unwrap();
}
