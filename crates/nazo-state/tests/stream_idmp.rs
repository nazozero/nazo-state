use nazo_state::{
    ByteStore, Change,
    native::{Native, NativeBackend, StreamAddOptions, StreamProducer},
};
use std::{
    io,
    time::{Duration, Instant},
};

#[test]
fn producer_limits_preserve_the_previous_configuration_on_error() -> io::Result<()> {
    let raw = ByteStore::new(1);
    let db = Native::new(&raw);
    db.xadd(b"s", b"1-0", &[(b"f", b"v")])?;
    db.xcfgset(b"s", Some(1), Some(1))?;
    db.xidmprecord(b"s", b"p", b"token", b"1-0")?;
    for (duration, size) in [
        (Some(0), None),
        (Some(86_401), None),
        (None, Some(0)),
        (None, Some(10_001)),
    ] {
        assert!(db.xcfgset(b"s", duration, size).is_err());
    }
    db.visit_xinfo_stream(b"s", |info| {
        let p = info.producer;
        assert_eq!((p.duration, p.max_size, p.entries), (1, 1, 1));
        Ok(())
    })?;
    db.xcfgset(b"s", Some(86_400), None)?;
    db.xcfgset(b"s", None, Some(10_000))?;
    db.visit_xinfo_stream(b"s", |info| {
        let p = info.producer;
        assert_eq!((p.duration, p.max_size, p.entries), (86_400, 10_000, 0));
        Ok(())
    })?;
    assert!(
        db.xidmprecord(b"s", b"", b"", b"bad")
            .unwrap_err()
            .to_string()
            .contains("stream ID")
    );
    for (producer, token) in [(b"".as_slice(), b"ok".as_slice()), (b"ok", b"")] {
        let error = db.xidmprecord(b"s", producer, token, b"1-0").unwrap_err();
        let options = StreamAddOptions {
            producer: Some(StreamProducer {
                producer,
                id: Some(token),
            }),
            ..Default::default()
        };
        let append = db
            .xadd_options(b"s", b"*", &[(b"f", b"v")], options)
            .unwrap_err();
        assert_eq!(error.to_string(), append.to_string());
    }
    assert_eq!(db.xlen(b"s")?, 1);
    Ok(())
}

#[test]
fn old_message_mapping_survives_reads_until_active_expiry() -> io::Result<()> {
    let store = ByteStore::new(2);
    let stream = Native::new(&store);
    stream.xadd(b"s", b"1-0", &[(b"f", b"first")])?;
    stream.xadd(b"s", b"2-0", &[(b"f", b"second")])?;
    stream.xcfgset(b"s", Some(600), Some(8))?;
    let deadline = Instant::now() + Duration::from_secs(600);
    store.native_expire(b"s", Some(deadline))?;
    stream.xidmprecord(b"s", b"producer", b"chosen", b"1-0")?;
    let options = || StreamAddOptions {
        producer: Some(StreamProducer {
            producer: b"producer",
            id: Some(b"chosen"),
        }),
        ..Default::default()
    };
    assert_eq!(
        stream.xadd_options(b"s", b"*", &[(b"f", b"ignored")], options())?,
        Some(b"1-0".to_vec())
    );
    stream.visit_xinfo_stream(b"s", |info| {
        let producer = info.producer;
        assert_eq!(
            (producer.entries, producer.added, producer.duplicates),
            (1, 1, 1)
        );
        Ok(())
    })?;
    // A conflicting mapping is still rejected before active maintenance.
    assert!(
        stream
            .xidmprecord(b"s", b"producer", b"chosen", b"2-0")
            .is_err()
    );
    #[cfg(feature = "key-watch")]
    let watches = store.watch_keys(&[b"s"])?;
    store.native_sweep_subexpiry(64)?;
    #[cfg(feature = "key-watch")]
    assert!(!watches[0].unchanged_at(Instant::now()));
    stream.visit_xinfo_stream(b"s", |info| {
        let producer = info.producer;
        assert_eq!(
            (producer.entries, producer.added, producer.duplicates),
            (0, 1, 1)
        );
        Ok(())
    })?;
    assert_eq!(
        store.native_update(b"s", |entry| (Change::Keep, entry.unwrap().expires_at))?,
        Some(deadline)
    );
    let added = stream
        .xadd_options(b"s", b"*", &[(b"f", b"new")], options())?
        .unwrap();
    assert_ne!(added, b"1-0");
    assert_eq!(
        stream.xadd_options(b"s", b"*", &[(b"f", b"ignored")], options())?,
        Some(added)
    );
    Ok(())
}

#[test]
fn producer_maintenance_is_independent_of_key_expiry_and_replica_controls() -> io::Result<()> {
    for (active, replica, paused) in [
        (false, false, false),
        #[cfg(feature = "replication")]
        (true, true, false),
        #[cfg(feature = "replication")]
        (false, true, false),
        (true, false, true),
        (false, false, true),
        #[cfg(feature = "replication")]
        (true, true, true),
    ] {
        let store = ByteStore::new(2);
        let stream = Native::new(&store);
        stream.xadd(b"s", b"1-0", &[(b"f", b"value")])?;
        stream.xidmprecord(b"s", b"producer", b"chosen", b"1-0")?;
        store.native_set_active_expiry(active);
        #[cfg(feature = "replication")]
        store.native_set_replica_mode(replica);
        if paused {
            store.native_set_expiry_pause(u64::MAX);
        }
        stream.visit_xinfo_stream(b"s", |info| {
            assert_eq!(info.producer.entries, 1);
            Ok(())
        })?;
        store.native_sweep_subexpiry(64)?;
        stream.visit_xinfo_stream(b"s", |info| {
            assert_eq!(
                info.producer.entries, 0,
                "active={active}, replica={replica}, paused={paused}"
            );
            assert_eq!(info.producer.added, 1);
            Ok(())
        })?;
        assert_eq!(stream.xlen(b"s")?, 1);
    }
    Ok(())
}
