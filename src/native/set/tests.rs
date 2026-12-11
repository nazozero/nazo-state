use crate::{ByteStore, Change, native::*};
use std::{
    collections::BTreeMap,
    io,
    time::{Duration, Instant},
};

#[test]
fn member_expiration_lookup_recreation_and_replica_controls() -> io::Result<()> {
    let raw = ByteStore::new(4);
    let db = Native::new(&raw);
    let deadline = Instant::now() + Duration::from_secs(60);
    let expired = BTreeMap::from([(b"a".as_slice(), 1)]);
    let install = |key: &[u8]| {
        let mut change = encode_set_expirations(&expired)?;
        if let Change::Put { expires_at, .. } = &mut change {
            *expires_at = Some(deadline);
        }
        raw.native_update(key, |_| (change, ()))
    };
    install(b"passive")?;
    assert_eq!(db.scard(b"passive")?, 1);
    assert!(db.smembers(b"passive")?.is_empty());
    assert_eq!(db.key_type(b"passive")?, "set");
    assert_eq!(db.smember_ttls(b"passive", &[b"a"], true, false)?, [-2]);
    assert_eq!(db.scard(b"passive")?, 1);
    assert!(!db.sismember(b"passive", b"a")?);
    assert_eq!(db.key_type(b"passive")?, "none");
    install(b"recreate")?;
    assert_eq!(db.sadd(b"recreate", &[b"b"])?, 1);
    assert_eq!(db.smembers(b"recreate")?, [b"b".to_vec()]);
    assert_eq!(db.pttl(b"recreate")?, -1);
    install(b"pop")?;
    assert!(db.spop_count(b"pop", 0, |_| 0)?.is_empty());
    assert_eq!(db.scard(b"pop")?, 1);
    assert!(db.spop_count(b"pop", 1, |_| 0)?.is_empty());
    assert_eq!(db.key_type(b"pop")?, "none");
    #[cfg(feature = "replication")]
    {
        install(b"replica")?;
        raw.native_set_replica_mode(true);
        assert!(!db.sismember(b"replica", b"a")?);
        assert_eq!(db.scard(b"replica")?, 1);
        assert_eq!(db.sweep_expired_fields(16)?, 0);
        raw.native_set_replica_mode(false);
        db.sweep_expired_fields(16)?;
        assert_eq!(db.key_type(b"replica")?, "none");
    }
    Ok(())
}

#[test]
fn member_expiration_moves_and_set_store_keep_source_deadlines() -> io::Result<()> {
    let raw = ByteStore::new(8);
    let db = Native::new(&raw);
    let early = raw.native_time_millis() + 60_000;
    let late = early + 10_000;
    db.sadd(b"left", &[b"a", b"b", b"c"])?;
    db.sadd(b"right", &[b"b", b"c", b"d"])?;
    db.smember_expire(
        b"left",
        &[b"a", b"b"],
        Some(early),
        SetExpireCondition::Always,
    )?;
    db.smember_expire(
        b"right",
        &[b"b", b"c"],
        Some(late),
        SetExpireCondition::Always,
    )?;
    assert_eq!(
        db.set_store(b"union", &[b"left", b"right"], SetOperation::Union)?,
        4
    );
    assert_eq!(
        db.smember_ttls(b"union", &[b"a", b"b", b"c", b"d"], true, false)?,
        [early as i64, late as i64, late as i64, -1]
    );
    assert_eq!(
        db.set_store(b"inter", &[b"left", b"right"], SetOperation::Intersection)?,
        2
    );
    assert_eq!(
        db.smember_ttls(b"inter", &[b"b", b"c"], true, false)?,
        [early as i64, late as i64]
    );
    assert_eq!(
        db.set_store(b"diff", &[b"left", b"right"], SetOperation::Difference)?,
        1
    );
    assert_eq!(
        db.smember_ttls(b"diff", &[b"a"], true, false)?,
        [early as i64]
    );
    assert!(db.smove(b"left", b"union", b"b")?);
    assert_eq!(
        db.smember_ttls(b"union", &[b"b"], true, false)?,
        [early as i64]
    );
    assert!(!db.sismember(b"left", b"b")?);
    db.set(b"wrong", b"string")?;
    assert!(!db.smove(b"missing", b"wrong", b"x")?);
    assert!(db.smove(b"left", b"wrong", b"missing").is_err());
    Ok(())
}

#[test]
fn set_store_accepts_more_than_sixty_four_source_keys() -> io::Result<()> {
    let raw = ByteStore::new(16);
    let db = Native::new(&raw);
    let names: Vec<_> = (0..96)
        .map(|index| format!("source-{index}").into_bytes())
        .collect();
    let keys: Vec<_> = names.iter().map(Vec::as_slice).collect();
    for key in &keys {
        db.sadd(key, &[*key])?;
    }
    assert_eq!(
        db.set_store(b"all", &keys, SetOperation::Union)?,
        keys.len()
    );
    assert_eq!(db.smembers(b"all")?.len(), keys.len());
    Ok(())
}
