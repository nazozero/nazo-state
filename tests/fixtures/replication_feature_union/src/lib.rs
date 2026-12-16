use nazo_state::{ByteStore, native::NativeBackend};

/// A compile-time witness for the core capability. With this fixture's default
/// feature disabled, this exact method call must fail with E0599.
pub fn enable_native_replica_policy(store: &ByteStore) {
    store.native_set_replica_mode(true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use nazo_state::native::{Native, encode_set_expirations};
    use nazo_state_server::{EmbeddedCommands, resp_codec::RespVersion};
    use std::{collections::BTreeMap, io};

    fn standalone_commands(runtime: &EmbeddedCommands<'_>) -> io::Result<()> {
        let mut client = runtime.connect(RespVersion::Resp2);
        let controls: &[&[&[u8]]] = &[
            &[b"REPLICAOF", b"127.0.0.1", b"1"],
            &[b"SLAVEOF", b"127.0.0.1", b"1"],
            &[b"REPLCONF", b"ACK", b"0"],
            &[b"PSYNC", b"?", b"-1"],
            &[b"SYNC"],
            &[b"FAILOVER"],
        ];
        for command in controls {
            let reply = client.command(command)?;
            assert!(reply.starts_with(b"-ERR unknown command"), "{reply:?}");
        }
        assert_eq!(
            client.command(&[
                b"COMMAND",
                b"INFO",
                b"REPLICAOF",
                b"SLAVEOF",
                b"REPLCONF",
                b"PSYNC",
                b"SYNC",
                b"FAILOVER",
            ])?,
            b"*6\r\n$-1\r\n$-1\r\n$-1\r\n$-1\r\n$-1\r\n$-1\r\n"
        );
        assert_eq!(client.command(&[b"WAIT", b"0", b"0"])?, b":0\r\n");

        let mut subscriber = runtime.connect(RespVersion::Resp2);
        assert_eq!(
            subscriber.command(&[b"SUBSCRIBE", b"events"])?,
            b"*3\r\n$9\r\nsubscribe\r\n$6\r\nevents\r\n:1\r\n"
        );
        // Ordinary transactions remain available with optional service
        // capabilities disabled. Publish and commit the value in the same EXEC.
        assert_eq!(client.command(&[b"MULTI"])?, b"+OK\r\n");
        assert_eq!(
            client.command(&[b"PUBLISH", b"events", b"payload"])?,
            b"+QUEUED\r\n"
        );
        assert_eq!(
            client.command(&[b"SET", b"committed", b"value"])?,
            b"+QUEUED\r\n"
        );
        assert_eq!(client.command(&[b"EXEC"])?, b"*2\r\n:1\r\n+OK\r\n");
        assert_eq!(
            subscriber.drain_pushes()?,
            b"*3\r\n$7\r\nmessage\r\n$6\r\nevents\r\n$7\r\npayload\r\n"
        );
        assert_eq!(client.command(&[b"GET", b"committed"])?, b"$5\r\nvalue\r\n");
        Ok(())
    }

    #[test]
    fn native_replica_policy_does_not_enable_service_replication() -> io::Result<()> {
        let store = ByteStore::new(4);
        store.set_bitmap_default_roaring(true);
        enable_native_replica_policy(&store);
        assert!(!store.native_active_expiry_enabled());
        assert!(!store.native_lazy_expiry_enabled());
        assert!(!store.native_bitmap_roaring());
        let members = BTreeMap::from([(b"member".as_slice(), 1)]);
        let value = encode_set_expirations(&members)?;
        store.native_update(b"expired", |_| (value, ()))?;

        let runtime = EmbeddedCommands::memory(&store);
        standalone_commands(&runtime)?;
        let mut client = runtime.connect(RespVersion::Resp2);
        assert_eq!(
            client.command(&[b"SISMEMBER", b"expired", b"member"])?,
            b":0\r\n"
        );
        let native = Native::new(&store);
        assert_eq!(native.scard(b"expired")?, 1);
        assert_eq!(
            client.command(&[b"SETBIT", b"host-bitmap", b"17", b"1"])?,
            b":0\r\n"
        );
        assert_eq!(native.key_type(b"host-bitmap")?, "string");
        assert!(!store.native_lazy_expiry_enabled());
        store.native_set_replica_mode(false);
        store.native_sweep_subexpiry(64)?;
        assert_eq!(native.key_type(b"expired")?, "none");
        assert!(store.native_bitmap_roaring());
        Ok(())
    }

    #[test]
    fn service_off_retains_write_and_sync_persistence_and_local_publication() -> io::Result<()> {
        let root = std::env::temp_dir().join(format!(
            "nazo-replication-feature-union-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        for sync in [false, true] {
            let path = root.join(format!("sync-{sync}"));
            if sync {
                let store = nazo_state::DurableStore::open(&path)?;
                standalone_commands(&EmbeddedCommands::sync(&store))?;
            } else {
                let store = nazo_state::WriteStore::open(&path)?;
                standalone_commands(&EmbeddedCommands::write(&store))?;
            }
            let reopened = nazo_state::DurableStore::open(&path)?;
            assert_eq!(
                Native::new(&reopened).get(b"committed")?,
                Some(b"value".to_vec())
            );
        }
        std::fs::remove_dir_all(root)
    }
}
