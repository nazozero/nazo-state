use super::*;

#[test]
fn truncated_member_preserves_the_set_cursor() -> io::Result<()> {
    let Change::Put { mut value, .. } = write(b's', 2, [[b"a".as_slice()], [b"second"]])? else {
        panic!()
    };
    value.pop();
    let mut cursor = RawSetCursor::open(&value)?;
    let rest = cursor.rest;
    for _ in 0..2 {
        assert!(cursor.next_item().is_err());
        assert_eq!(cursor.current(), Some(b"a".as_slice()));
        assert_eq!(cursor.rest, rest);
    }
    Ok(())
}

#[cfg(all(test, feature = "persistence"))]
#[test]
fn deadline_effect_checks_span_and_index() {
    let mut w = Writer::new(b'e', 128, 0).unwrap();
    for i in 0u32..128 {
        w.push([i.to_be_bytes().as_slice(), b"v", &1u64.to_le_bytes()])
            .unwrap();
    }
    let Change::Put { mut value, .. } = w.finish() else {
        unreachable!()
    };
    let pos = value.len() - 8;
    let patch = crate::BytePatch::single(value.len(), pos, &2_u64.to_le_bytes()).unwrap();
    assert_eq!(
        deadline_effect(&value, &patch),
        Some((127u32.to_be_bytes().as_slice(), 2))
    );
    let bad = crate::BytePatch::single(value.len(), pos - 1, &2_u64.to_le_bytes()).unwrap();
    assert_eq!(deadline_effect(&value, &bad), None);
    value[6] ^= 1;
    assert_eq!(deadline_effect(&value, &patch), None);
}
