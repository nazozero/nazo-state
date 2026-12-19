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
            matches(&pattern(p), key, &mut { MATCH_WORK }).unwrap(),
            yes,
            "{p:?} {key:?}"
        );
    }
}
