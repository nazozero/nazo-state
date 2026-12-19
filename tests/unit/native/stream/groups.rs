use super::*;

#[test]
fn empty_reactor_retry_does_not_publish_activity() {
    let store = crate::ByteStore::new(1);
    let db = Native::new(&store);
    db.xgroup_create(b"s", b"g", b"0", true).unwrap();
    db.xgroup_consumer(b"s", b"g", b"c", false).unwrap();
    db.edit(b"s", |value| {
        let (meta, records) = open(value)?;
        let mut groups = open_directory(split(value)?.1)?;
        groups
            .get_mut(b"g".as_slice())
            .unwrap()
            .consumers
            .get_mut(b"c".as_slice())
            .unwrap()
            .seen = 1;
        Ok((Change::set(encode(meta, records, &groups)?), ()))
    })
    .unwrap();
    let request = || StreamDelivery {
        group: b"g",
        consumer: b"c",
        after: b">",
        count: 1,
        no_ack: false,
    };
    let seen = || {
        db.0.native_read(b"s", |v| {
            let directory = open_directory(split(v)?.1)?;
            Ok::<_, io::Error>(directory[b"g".as_slice()].consumers[b"c".as_slice()].seen)
        })
        .unwrap()
        .unwrap()
    };
    assert_eq!(
        db.visit_xreadgroup_attempt(b"s", request(), false, |_, _| unreachable!())
            .unwrap(),
        0
    );
    assert_eq!(seen(), 1);
    assert_eq!(
        db.visit_xreadgroup(b"s", request(), |_, _| unreachable!())
            .unwrap(),
        0
    );
    assert!(seen() > 1);
}

#[test]
fn autoclaim_bounds_its_scan_and_rolls_back_reply_failure() {
    let store = crate::ByteStore::new(1);
    let db = Native::new(&store);
    db.xgroup_create(b"s", b"g", b"0", true).unwrap();
    for i in 1..=13 {
        let id = format!("{i}-0");
        db.xadd(b"s", id.as_bytes(), &[(b"f", b"v")]).unwrap();
    }
    db.visit_xreadgroup(
        b"s",
        StreamDelivery {
            group: b"g",
            consumer: b"old",
            after: b">",
            count: 0,
            no_ack: false,
        },
        |_, _| Ok(()),
    )
    .unwrap();
    let request = |min_idle_ms| StreamAutoClaim {
        group: b"g",
        consumer: b"other",
        min_idle_ms,
        start: b"0-0",
        count: 1,
        just_id: false,
    };
    db.visit_xautoclaim(b"s", request(u64::MAX), |page| {
        assert_eq!(page.next, b"11-0");
        assert!(page.entries.is_empty());
        Ok(())
    })
    .unwrap();
    assert!(
        db.visit_xautoclaim(b"s", request(0), |page| {
            assert_eq!(page.entries[0].0, b"1-0");
            Err(invalid("reply rejected"))
        })
        .is_err()
    );
    let pending = db
        .xpending_range(
            b"s",
            b"g",
            PendingRange {
                start: b"1-0",
                end: b"1-0",
                count: 1,
                consumer: Some(b"old"),
                min_idle_ms: 0,
            },
        )
        .unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].deliveries, 1);
}

#[test]
fn reply_failure_is_non_mutating_and_groups_preserve_entry_order_and_ttl() {
    let store = crate::ByteStore::new(2);
    let db = Native::new(&store);
    let future = std::time::Instant::now() + std::time::Duration::from_secs(60);
    db.xadd(b"s", b"1-0", &[(b"field", b"1")]).unwrap();
    db.xadd(b"s", b"2-0", &[(b"field", b"2")]).unwrap();
    store.expire(b"s", Some(future)).unwrap();
    db.xgroup_create(b"s", b"g", b"0", false).unwrap();
    let read = || StreamDelivery {
        group: b"g",
        consumer: b"one",
        after: b">",
        count: 2,
        no_ack: false,
    };
    assert!(
        db.visit_xreadgroup(b"s", read(), |_, _| Err(invalid("reply too large")))
            .is_err()
    );
    assert_eq!(db.xpending(b"s", b"g").unwrap().count, 0);
    let mut seen = Vec::new();
    assert_eq!(
        db.visit_xreadgroup(b"s", read(), |id, _| {
            seen.push(id.to_vec());
            Ok(())
        })
        .unwrap(),
        2
    );
    assert_eq!(seen, [b"1-0", b"2-0"]);
    assert_eq!(store.expiration(b"s"), Some(Some(future)));
    let rows = db
        .xpending_range(
            b"s",
            b"g",
            PendingRange {
                start: b"(1-0",
                end: b"+",
                count: 2,
                consumer: Some(b"one"),
                min_idle_ms: 0,
            },
        )
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, b"2-0");
    let claim = StreamClaim {
        group: b"g",
        consumer: b"two",
        min_idle_ms: 0,
        ids: &[b"2-0", b"1-0"],
        options: StreamClaimOptions::default(),
    };
    let mut claimed = Vec::new();
    assert_eq!(
        db.visit_xclaim(b"s", claim, |id, _| {
            claimed.push(id.to_vec());
            Ok(())
        })
        .unwrap(),
        2
    );
    assert_eq!(claimed, [b"2-0", b"1-0"]);
    let rows = db
        .xpending_range(
            b"s",
            b"g",
            PendingRange {
                start: b"-",
                end: b"+",
                count: 2,
                consumer: Some(b"two"),
                min_idle_ms: 0,
            },
        )
        .unwrap();
    assert!(rows.iter().all(|row| row.deliveries == 2));
    assert_eq!(db.xgroup_consumer(b"s", b"g", b"two", true).unwrap(), 2);
    assert_eq!(db.xpending(b"s", b"g").unwrap().count, 0);
    assert_eq!(db.xlen(b"s").unwrap(), 2);
}
