use super::*;
#[test]
fn prepared_spans_must_cover_the_buffer_and_not_overlap() {
    let bytes = vec![1, 2, 3];
    for spans in [
        [(1, 2), (2, 1)],
        [(0, 1), (3, 2)],
        [(usize::MAX, 1), (0, 2)],
        [(0, 1), (2, 1)],
        [(0, 2), (2, 2)],
    ] {
        assert!(BytePatch::from_buffer(4, bytes.clone(), &spans).is_err());
    }
    let patch = BytePatch::from_buffer(4, bytes, &[(3, 1), (1, 0), (0, 2)]).unwrap();
    let mut value = [0u8; 4];
    patch.apply(&mut value).unwrap();
    assert_eq!(value, [2, 3, 0, 1]);
}

#[test]
fn composed_patches_preserve_order_and_reject_extent_or_budget_changes() {
    let mut first = BytePatch::new(12);
    first.replace(2, b"abcd").unwrap();
    let mut next = BytePatch::new(12);
    next.replace(4, b"XYZ").unwrap();
    assert!(!first.append(&next, first.prepared_bytes()).unwrap());
    let mut value = *b"012345678901";
    first.apply(&mut value).unwrap();
    assert_eq!(&value, b"01abcd678901");
    assert!(first.append(&next, 1024).unwrap());
    first.apply(&mut value).unwrap();
    assert_eq!(&value, b"01abXYZ78901");
    assert!(first.preserves_prefix(2));
    assert!(!first.preserves_prefix(3));
    assert!(first.append(&BytePatch::new(13), 1024).is_err());
    assert!(first.apply(&mut [0; 11]).is_err());
}

#[test]
fn complete_value_fallback_preserves_errors_and_deadlines() -> io::Result<()> {
    let expires_at = Some(std::time::Instant::now());
    let entry = Some(EntryRef {
        value: b"abc".as_slice(),
        allocated_bytes: 0,
        access_word: 0,
        access: None,
        no_evict: false,
        expires_at,
    });
    let (change, result) =
        ByteEdit::prepare_change::<()>(entry, |_| Err(io::Error::other("prepare")));
    assert!(matches!(change, Change::Keep));
    assert_eq!(result.unwrap_err().to_string(), "prepare");
    let patch =
        |len| ByteEdit::prepare_change(entry, |_| Ok((ByteEdit::Patch(BytePatch::new(len)), 1)));
    let (change, result) = patch(4);
    assert!(matches!(change, Change::Keep));
    assert!(result.is_err());
    let (change, result) = patch(3);
    assert!(matches!(change, Change::Keep));
    assert_eq!(result?, 1);
    let (change, result) = ByteEdit::prepare_change(entry, |_| {
        Ok((ByteEdit::Patch(BytePatch::single(3, 1, b"x")?), 2))
    });
    let Change::Put {
        value,
        expires_at: after,
    } = change
    else {
        panic!()
    };
    assert_eq!(result?, 2);
    assert_eq!(value, b"axc");
    assert_eq!(after, expires_at);
    Ok(())
}
