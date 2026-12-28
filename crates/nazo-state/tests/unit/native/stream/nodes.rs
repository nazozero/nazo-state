use super::packed_width;

#[test]
fn only_canonical_integers_use_numeric_widths() {
    assert_eq!(packed_width(b"0"), 2);
    assert_eq!(packed_width(b"-1"), 3);
    for n in [i64::MIN, i64::MAX] {
        assert_eq!(packed_width(n.to_string().as_bytes()), 10);
    }
    for bytes in [
        b"-0".as_slice(),
        b"+1",
        b"00",
        b"01",
        b"-01",
        b"9223372036854775808",
        b"-9223372036854775809",
    ] {
        assert_eq!(packed_width(bytes), bytes.len() + 2);
    }
}
