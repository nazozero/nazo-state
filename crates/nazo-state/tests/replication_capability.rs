use nazo_state::{
    ByteStore, Keyspace,
    native::{Native, NativeBackend, encode_set_expirations},
};
use std::{collections::BTreeMap, io, sync::Arc};

fn expired_member(backend: &impl NativeBackend, key: &[u8]) -> io::Result<()> {
    let members = BTreeMap::from([(b"member".as_slice(), 1)]);
    let value = encode_set_expirations(&members)?;
    backend.native_update(key, |_| (value, ()))
}

fn ordinary_policy(backend: &impl NativeBackend) -> io::Result<()> {
    let db = Native::new(backend);
    assert!(backend.native_active_expiry_enabled());
    assert!(backend.native_lazy_expiry_enabled());
    assert!(backend.native_bitmap_roaring());
    assert!(!db.setbit(b"ordinary-bitmap", 17, true)?);
    assert_eq!(db.key_type(b"ordinary-bitmap")?, "bitmap");

    // The active-expiry switch does not disable lazy member reclamation.
    backend.native_set_active_expiry(false);
    assert!(!backend.native_active_expiry_enabled());
    assert!(backend.native_lazy_expiry_enabled());
    expired_member(backend, b"ordinary-lazy")?;
    assert_eq!(db.scard(b"ordinary-lazy")?, 1);
    assert!(!db.sismember(b"ordinary-lazy", b"member")?);
    assert_eq!(db.scard(b"ordinary-lazy")?, 0);
    backend.native_set_active_expiry(true);

    // Pause is a neutral expiry control even when replication is compiled out.
    backend.native_set_expiry_pause(u64::MAX);
    assert!(!backend.native_active_expiry_enabled());
    assert!(!backend.native_lazy_expiry_enabled());
    expired_member(backend, b"ordinary-paused")?;
    assert!(!db.sismember(b"ordinary-paused", b"member")?);
    assert_eq!(db.scard(b"ordinary-paused")?, 1);
    assert_eq!(backend.native_sweep_subexpiry(64)?, 0);
    backend.native_set_expiry_pause(0);
    assert!(backend.native_active_expiry_enabled());
    assert!(backend.native_lazy_expiry_enabled());
    backend.native_sweep_subexpiry(64)?;
    assert_eq!(db.key_type(b"ordinary-paused")?, "none");
    Ok(())
}

#[cfg(feature = "replication")]
fn replica_policy(backend: &impl NativeBackend) -> io::Result<()> {
    let db = Native::new(backend);
    backend.native_set_replica_mode(true);
    assert!(!backend.native_active_expiry_enabled());
    assert!(!backend.native_lazy_expiry_enabled());
    assert!(!backend.native_bitmap_roaring());

    expired_member(backend, b"replica-member")?;
    assert!(!db.sismember(b"replica-member", b"member")?);
    assert_eq!(db.scard(b"replica-member")?, 1);
    assert_eq!(backend.native_sweep_subexpiry(64)?, 0);
    assert_eq!(db.scard(b"replica-member")?, 1);

    // A replica suppresses only implicit conversion. Explicit conversion and
    // editing an existing roaring image remain valid native operations.
    assert!(!db.setbit(b"replica-bitmap", 17, true)?);
    assert_eq!(db.key_type(b"replica-bitmap")?, "string");
    db.bitmap_convert(b"replica-bitmap")?;
    assert_eq!(db.key_type(b"replica-bitmap")?, "bitmap");
    assert!(!db.setbit(b"replica-bitmap", 33, true)?);
    assert_eq!(db.key_type(b"replica-bitmap")?, "bitmap");
    assert!(db.getbit(b"replica-bitmap", 17)?);
    assert!(db.getbit(b"replica-bitmap", 33)?);

    backend.native_set_replica_mode(false);
    assert!(backend.native_active_expiry_enabled());
    assert!(backend.native_lazy_expiry_enabled());
    assert!(backend.native_bitmap_roaring());
    backend.native_sweep_subexpiry(64)?;
    assert_eq!(db.key_type(b"replica-member")?, "none");
    assert!(!db.setbit(b"promoted-bitmap", 17, true)?);
    assert_eq!(db.key_type(b"promoted-bitmap")?, "bitmap");

    // Promotion must not turn an explicitly disabled active scheduler on.
    backend.native_set_active_expiry(false);
    backend.native_set_replica_mode(true);
    backend.native_set_replica_mode(false);
    assert!(!backend.native_active_expiry_enabled());
    assert!(backend.native_lazy_expiry_enabled());
    backend.native_set_active_expiry(true);
    Ok(())
}

#[test]
fn ordinary_expiry_pause_and_bitmap_policy_survive_every_core_feature_set() -> io::Result<()> {
    let raw = ByteStore::new(4);
    raw.set_bitmap_default_roaring(true);
    ordinary_policy(&raw)?;

    let shared = Arc::new(ByteStore::new(4));
    shared.set_bitmap_default_roaring(true);
    ordinary_policy(&shared)?;
    let selected = Keyspace::select(shared, 7);
    ordinary_policy(selected.backend())
}

#[test]
#[cfg(feature = "replication")]
fn replica_policy_delegates_through_native_references_arc_and_keyspace() -> io::Result<()> {
    let direct = ByteStore::new(4);
    direct.set_bitmap_default_roaring(true);
    replica_policy(&direct)?;

    let referenced = ByteStore::new(4);
    referenced.set_bitmap_default_roaring(true);
    replica_policy(&&referenced)?;

    let shared = Arc::new(ByteStore::new(4));
    shared.set_bitmap_default_roaring(true);
    replica_policy(&shared)?;
    let selected = Keyspace::select(shared, 7);
    replica_policy(selected.backend())
}

#[test]
#[cfg(feature = "persistence")]
fn durable_and_publish_first_delegates_preserve_native_policy_and_reopen() -> io::Result<()> {
    use nazo_state::{PersistentStore, PublishFirstStore};
    use std::path::{Path, PathBuf};

    struct Directory(PathBuf);
    impl Drop for Directory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn check<const SYNC: bool>(directory: &Path) -> io::Result<()> {
        for published in [false, true] {
            let path = directory.join(format!("sync-{SYNC}-publish-first-{published}"));
            if published {
                let store = PublishFirstStore::<SYNC>::open_with_shards(&path, 4)?;
                store.set_bitmap_default_roaring(true);
                ordinary_policy(&store)?;
                #[cfg(feature = "replication")]
                replica_policy(&store)?;
            } else {
                let store = PersistentStore::<SYNC>::open_with_shards(&path, 4)?;
                store.set_bitmap_default_roaring(true);
                ordinary_policy(&store)?;
                #[cfg(feature = "replication")]
                replica_policy(&store)?;
            }
            let reopened = PersistentStore::<SYNC>::open_with_shards(&path, 4)?;
            let db = Native::new(&reopened);
            assert_eq!(db.key_type(b"ordinary-bitmap")?, "bitmap");
            assert!(db.getbit(b"ordinary-bitmap", 17)?);
            assert_eq!(db.key_type(b"ordinary-paused")?, "none");
            #[cfg(feature = "replication")]
            {
                assert_eq!(db.key_type(b"replica-member")?, "none");
                assert_eq!(db.key_type(b"replica-bitmap")?, "bitmap");
                assert!(db.getbit(b"replica-bitmap", 17)?);
                assert!(db.getbit(b"replica-bitmap", 33)?);
                assert_eq!(db.key_type(b"promoted-bitmap")?, "bitmap");
            }
        }
        Ok(())
    }

    let directory = Directory(std::env::temp_dir().join(format!(
        "nazo-native-replication-capability-{}",
        std::process::id()
    )));
    let _ = std::fs::remove_dir_all(&directory.0);
    check::<false>(&directory.0)?;
    check::<true>(&directory.0)
}
