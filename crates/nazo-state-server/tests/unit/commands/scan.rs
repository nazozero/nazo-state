use super::*;
#[test]
fn binary_glob_without_recursive_backtracking() {
    for (p, key, yes) in [
        (b"a*[^d-f]?\\*".as_slice(), b"abc\0*".as_slice(), true),
        (b"a*[^d-f]?\\*", b"ad\0*", false),
        (b"*", b"", true),
        (b"?", b"", false),
        (b"[z-a]", b"x", true),
        (b"[\\]]", b"]", true),
        (b"\xff?", b"\xff\0", true),
    ] {
        assert_eq!(
            matches(&ByteGlob::new(p), key, &mut { MATCH_WORK }).unwrap(),
            yes,
            "{p:?} {key:?}"
        );
    }
}

#[test]
fn key_and_acl_patterns_preserve_unsigned_ranges_and_work_limits() {
    let range = ByteGlob::new(b"[\x7f-\x80]");
    for byte in 0..=u8::MAX {
        assert_eq!(member_matches(&range, &[byte]), matches!(byte, 127 | 128));
    }
    assert!(member_matches(&ByteGlob::new(b"*"), b""));
    let compiled = ByteGlob::new(b"*z");
    let mut budget = 3;
    assert!(matches(&compiled, b"az", &mut budget).unwrap());
    assert_eq!(budget, 0);
    assert_eq!(
        matches(&compiled, b"z", &mut budget).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert!(!member_matches(&compiled, &vec![b'a'; MATCH_WORK]));
}
