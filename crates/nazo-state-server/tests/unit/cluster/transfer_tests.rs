use super::*;
fn install(db: &impl Engine, ranges: &[(u16, u16)], bytes: &[u8]) -> io::Result<()> {
    let slots = super::super::slot_mask(ranges).ok_or_else(invalid)?;
    prepare(&slots, bytes)?.install(db)
}
use crate::engine::Memory;

#[test]
fn slot_image_round_trip_preserves_binary_keys_deadlines_and_eviction_protection() {
    let source = Memory::new(4);
    let target = Memory::new(4);
    let db = Database::new(&source, 0);
    let key = b"\xff{image}\x00";
    let selected = slot(key);
    let ranges = &[(selected, selected)];
    let deadline = db.command_time() + Duration::from_secs(60);
    let encoded = nazo_state::native::encode_string(b"\xffvalue");
    db.command_scope(|_| {
        Ok((
            vec![(
                key.to_vec(),
                TransactionEdit::Put {
                    value: encoded.to_vec(),
                    expires_at: Some(deadline),
                    no_evict: true,
                    access: Default::default(),
                },
            )],
            (),
        ))
    })
    .unwrap();
    db.put(b"{image}second", b"another", None).unwrap();
    db.put(b"outside", b"skip", None).unwrap();
    let image = capture(&source, ranges, None).unwrap();
    assert_eq!(capture(&source, ranges, None).unwrap(), image);
    install(&target, ranges, &image).unwrap();
    let imported = Database::new(&target, 0);
    imported
        .entry(key, |row| {
            let row = row.unwrap();
            assert!(row.no_evict);
            assert_eq!(row.value, encoded.as_ref());
            assert_eq!(
                rdb::deadline(row.expires_at).unwrap(),
                rdb::deadline(Some(deadline)).unwrap()
            );
        })
        .unwrap();
    imported
        .get(b"outside", |row| assert!(row.is_none()))
        .unwrap();
    assert_eq!(capture(&target, ranges, None).unwrap(), image);
    assert!(install(&target, ranges, &image).is_err());
}

#[test]
fn invalid_or_conflicting_image_leaves_all_target_keys_unchanged() {
    let source = Memory::new(4);
    let target = Memory::new(4);
    source.put(b"{test}one", b"one", None).unwrap();
    source.put(b"{test}two", b"two", None).unwrap();
    let selected = slot(b"{test}one");
    let ranges = &[(selected, selected)];
    let mut image = capture(&source, ranges, None).unwrap();
    assert!(install(&target, &[(selected ^ 1, selected ^ 1)], &image).is_err());
    image[0] ^= 1;
    assert!(install(&target, ranges, &image).is_err());
    image[0] ^= 1;
    target.put(b"{test}other", b"retained", None).unwrap();
    assert_eq!(
        install(&target, ranges, &image).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    target
        .get(b"{test}other", |v| {
            assert_eq!(v, Some(b"retained".as_slice()))
        })
        .unwrap();
    target.get(b"{test}one", |v| assert!(v.is_none())).unwrap();
    target.get(b"{test}two", |v| assert!(v.is_none())).unwrap();
}

#[test]
fn image_capture_and_conflicts_do_not_count_as_key_access() -> io::Result<()> {
    let source = Memory::new(1);
    let target = Memory::new(1);
    let key = b"{meta}k";
    let ranges = &[(slot(key), slot(key))];
    let freq = |db: &Memory| db.key_memory(key).unwrap().frequency;
    for db in [&source, &target] {
        db.configure_access(nazo_state::AccessConfig {
            mode: nazo_state::AccessMode::Lfu,
            lfu_log_factor: 0,
            lfu_decay_minutes: 0,
        })?;
        db.put(key, b"value", None)?;
    }
    let before = (freq(&source), freq(&target));
    let image = capture(&source, ranges, None)?;
    assert!(capture(&source, ranges, Some(&image))?.is_empty());
    assert_eq!(
        install(&target, ranges, &image).unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    assert_eq!((freq(&source), freq(&target)), before);
    source.get(key, |_| ())?;
    assert_eq!(freq(&source), before.0 + 1);
    Ok(())
}
