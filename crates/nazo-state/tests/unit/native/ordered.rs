#[cfg(feature = "persistence")]
use super::*;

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
