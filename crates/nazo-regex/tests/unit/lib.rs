use super::Expression;

#[test]
fn byte_patterns_and_reference_repetition() {
    for (pattern, text) in [
        (b"*".as_slice(), b"anything".as_slice()),
        (b"\x00.", b"a\x00\xff"),
        (b"[[:alpha:]]+", b"HELLO"),
        (br"\Q[.*\E", b"x[.*x"),
    ] {
        assert!(Expression::compile(pattern, true).unwrap().is_match(text));
    }
    assert!(
        Expression::compile(br"(a)\1", false)
            .unwrap_err()
            .to_string()
            .ends_with("backreferences are not supported")
    );
    assert!(
        Expression::compile(br"\1", false)
            .unwrap_err()
            .to_string()
            .contains("Invalid back reference")
    );
}

#[test]
fn binary_assertions_and_ascii_classes() {
    for (pattern, text, expected) in [
        (br"a$".as_slice(), b"a\0tail".as_slice(), false),
        (br"a+$", b"a\0tail", true),
        (br"\b!", b"!", true),
        (br"\B!", b"!", false),
        (br"\<!", b"!", false),
        (br"[[:alpha:]]", b"\xff", false),
        (br"(?n)^b$", b"a\nb\nc", false),
    ] {
        assert_eq!(
            Expression::compile(pattern, false).unwrap().is_match(text),
            expected,
            "{pattern:?}"
        );
    }
}

#[test]
fn named_classes_keep_the_supported_set() {
    for name in ["ascii", "blank", "other"] {
        let pattern = format!("[[:{name}:]]");
        assert!(
            Expression::compile(pattern.as_bytes(), false)
                .unwrap_err()
                .to_string()
                .ends_with("Unknown character class name")
        );
    }
    let hex = Expression::compile(b"[[:xdigit:]]", false).unwrap();
    assert!(hex.is_match(b"F"));
    assert!(!hex.is_match(b"G"));
}
