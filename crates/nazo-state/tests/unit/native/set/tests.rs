use crate::{ByteStore, Change, native::*};
use std::{
    collections::BTreeMap,
    io,
    time::{Duration, Instant},
};

#[test]
fn member_reads_reject_packed_and_resident_non_sets_before_visiting() -> io::Result<()> {
    let raw = ByteStore::new(1);
    let db = Native::new(&raw);
    db.hset(b"h", b"field", b"value")?;
    db.xadd(b"x", b"1-0", &[(b"f", &[b'x'; 16384])])?;
    db.xadd(b"x", b"2-0", &[(b"f", b"v")])?;
    assert!(raw.native_set_read(b"x", |v| Ok(matches!(v, SetView::Stream(_))))?);
    for key in [b"h", b"x"] {
        for error in [
            db.scard(key).unwrap_err(),
            db.sismember(key, b"one").unwrap_err(),
            db.smismember(key, &[b"one", b"two"]).unwrap_err(),
            db.smembers(key).unwrap_err(),
            db.visit_smembers(key, |_| panic!("unexpected member"))
                .unwrap_err(),
            db.smember_ttls(key, &[b"one"], false, false).unwrap_err(),
        ] {
            assert!(error.to_string().starts_with("WRONGTYPE"));
        }
    }
    assert_eq!(db.scard(b"missing")?, 0);
    assert_eq!(db.smember_ttls(b"missing", &[b"one"], false, false)?, [-2]);
    Ok(())
}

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

#[test]
fn leapfrog_intersection_handles_raw_resident_mixed_skewed_duplicates_wrongtype_and_limit()
-> io::Result<()> {
    let raw = ByteStore::new(16);
    let db = Native::new(&raw);

    // 1. Raw b'S' (1024 items created in one SADD) matching extended.py benchmark shape.
    let ext_a: Vec<Vec<u8>> = (0..1024u32).map(|i| i.to_string().into_bytes()).collect();
    let ext_b: Vec<Vec<u8>> = (992..2016u32).map(|i| i.to_string().into_bytes()).collect();
    let ext_a_ref: Vec<&[u8]> = ext_a.iter().map(Vec::as_slice).collect();
    let ext_b_ref: Vec<&[u8]> = ext_b.iter().map(Vec::as_slice).collect();
    assert_eq!(db.sadd(b"ext_a", &ext_a_ref)?, 1024);
    assert_eq!(db.sadd(b"ext_b", &ext_b_ref)?, 1024);

    // 2. Promoted Resident NativeSet (mutated after initial SADD).
    assert_eq!(db.sadd(b"res_a", &ext_a_ref)?, 1024);
    assert_eq!(db.sadd(b"res_a", &[b"9999"])?, 1);
    assert_eq!(db.srem(b"res_a", &[b"9999"])?, 1);
    assert_eq!(db.sadd(b"res_b", &ext_b_ref)?, 1024);
    assert_eq!(db.sadd(b"res_b", &[b"9999"])?, 1);
    assert_eq!(db.srem(b"res_b", &[b"9999"])?, 1);

    // 3. Small raw b's' (< 64 items) for skewed / mixed intersection.
    let small: Vec<Vec<u8>> = (992..1008u32).map(|i| i.to_string().into_bytes()).collect();
    let small_ref: Vec<&[u8]> = small.iter().map(Vec::as_slice).collect();
    assert_eq!(db.sadd(b"small", &small_ref)?, 16);

    // Non-set key for WRONGTYPE verification.
    db.set(b"str_key", b"not_a_set")?;

    let mut expected_32: Vec<Vec<u8>> =
        (992..1024u32).map(|i| i.to_string().into_bytes()).collect();
    expected_32.sort();

    let mut expected_16 = small.clone();
    expected_16.sort();

    let run_inter = |keys: &[&[u8]], limit: usize| -> io::Result<Vec<Vec<u8>>> {
        let mut out = Vec::new();
        let mut emit = |x: &[u8]| {
            out.push(x.to_vec());
            Ok(())
        };
        let n = raw
            .intersection(keys, limit, Some(&mut emit))?
            .expect("untimed intersection uses fast path");
        assert_eq!(n, out.len());
        Ok(out)
    };

    // Raw x Raw, Resident x Resident, Mixed Raw x Resident.
    assert_eq!(run_inter(&[b"ext_a", b"ext_b"], 0)?, expected_32);
    assert_eq!(run_inter(&[b"res_a", b"res_b"], 0)?, expected_32);
    assert_eq!(run_inter(&[b"ext_a", b"res_b"], 0)?, expected_32);
    assert_eq!(run_inter(&[b"res_a", b"ext_b"], 0)?, expected_32);

    // Skewed & multi-set (4 sets, mixed encodings).
    assert_eq!(
        run_inter(&[b"ext_a", b"ext_b", b"small", b"res_a"], 0)?,
        expected_16
    );
    assert_eq!(run_inter(&[b"small", b"res_b"], 0)?, expected_16);

    // Duplicate keys.
    let mut expected_1024 = ext_a.clone();
    expected_1024.sort();
    assert_eq!(run_inter(&[b"ext_a", b"ext_a"], 0)?, expected_1024);

    // Limit early exit (SINTERCARD ... LIMIT 5) with and without visitor.
    assert_eq!(run_inter(&[b"ext_a", b"ext_b"], 5)?, expected_32[..5]);
    assert_eq!(raw.intersection(&[b"ext_a", b"ext_b"], 5, None)?, Some(5));
    assert_eq!(raw.intersection(&[b"ext_a"], 5, None)?, Some(5));

    // Missing key returns 0, EXCEPT when another key is WRONGTYPE (must error!).
    assert_eq!(
        run_inter(&[b"ext_a", b"missing"], 0)?,
        Vec::<Vec<u8>>::new()
    );
    assert!(
        raw.intersection(&[b"missing", b"str_key"], 0, None)
            .is_err()
    );
    assert!(raw.intersection(&[b"ext_a", b"str_key"], 0, None).is_err());

    // Single distinct input and a multi-way intersection with destination aliasing.
    assert_eq!(
        db.set_store(b"dst", &[b"small", b"small"], SetOperation::Intersection)?,
        16
    );
    assert_eq!(db.smembers(b"dst")?, expected_16);
    db.sadd(b"dst", &[b"0", b"2015"])?;
    let keys: &[&[u8]] = &[b"dst", b"res_b", b"ext_a", b"dst"];
    let expected = run_inter(keys, 0)?;
    assert_eq!(expected, expected_16);
    assert_eq!(raw.intersection(keys, 3, None)?, Some(3));
    assert_eq!(
        db.set_store(b"dst", keys, SetOperation::Intersection)?,
        expected.len()
    );
    assert_eq!(db.smembers(b"dst")?, expected);

    // SINTERSTORE untimed fast path: populated, overwrite, and empty delete.
    assert_eq!(
        db.set_store(b"dst", &[b"ext_a", b"ext_b"], SetOperation::Intersection)?,
        32
    );
    assert_eq!(db.smembers(b"dst")?, expected_32);
    assert_eq!(
        db.set_store(b"dst", &[b"ext_a", b"missing"], SetOperation::Intersection)?,
        0
    );
    assert!(db.smembers(b"dst")?.is_empty());
    assert!(
        db.set_store(
            b"dst",
            &[b"missing", b"str_key"],
            SetOperation::Intersection
        )
        .is_err()
    );

    Ok(())
}

#[test]
fn member_pages_seek_across_sparse_index_and_resident_boundaries() -> io::Result<()> {
    let store = ByteStore::new(2);
    let db = Native::new(&store);
    for n in [3, 64, 65, 256, 1900] {
        let members: Vec<_> = (0..n).map(|i| format!("m{i:05}")).collect();
        let values = members.iter().map(String::as_bytes).collect::<Vec<_>>();
        let key = format!("s:{n}");
        db.sadd(key.as_bytes(), &values)?;
        for (first, end) in [
            (0, 1),
            (1, 3),
            (15, 17),
            (16, 32),
            (63, 65),
            (127, 129),
            (1800, 2000),
            (usize::MAX, usize::MAX),
        ] {
            let mut page = Vec::new();
            let more = db.visit_smembers_page(key.as_bytes(), first, end, |v| {
                page.push(v.to_vec());
                Ok(())
            })?;
            assert_eq!(more, n > end);
            assert_eq!(page, values[first.min(n)..end.min(n)]);
        }
    }
    Ok(())
}
