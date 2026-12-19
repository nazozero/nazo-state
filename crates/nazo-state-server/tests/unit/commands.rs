use super::score;

#[test]
fn scores_allow_explicit_infinity_and_representable_subnormals() {
    assert_eq!(score(b"+infinity").unwrap(), f64::INFINITY);
    assert_eq!(score(b"-inf").unwrap(), f64::NEG_INFINITY);
    assert_eq!(score(b"5e-324").unwrap().to_bits(), 1);
    assert_eq!(score(b"0e-99999").unwrap(), 0.0);
    for invalid in [b"1e99999".as_slice(), b"-1e-99999", b"NaN", b" 1", b"12x"] {
        assert!(score(invalid).is_err());
    }
}
