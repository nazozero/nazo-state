use super::*;

fn words(raw: &[u8], dialect: u8) -> Vec<&[u8]> {
    let mut at = 0;
    let mut words = Vec::new();
    while at < raw.len() {
        at = skip(raw, at, dialect);
        if at == raw.len() {
            break;
        }
        let end = word_end(raw, at, dialect);
        assert!(end > at, "operator at {at}");
        words.push(&raw[at..end]);
        at = end;
    }
    words
}

#[test]
fn punctuation_and_invalid_escapes_separate_query_terms() {
    for dialect in 1..=4 {
        for separator in b",./+!&`?=#\\\n\r\t" {
            let raw = [b"hello".as_slice(), &[*separator], b"world"].concat();
            assert_eq!(words(&raw, dialect), [b"hello".as_slice(), b"world"]);
        }
        assert_eq!(
            words(br"hello\qworld", dialect),
            [b"hello".as_slice(), b"qworld"]
        );
        for raw in [
            br"hello\,world".as_slice(),
            br"hello\ world",
            br"hello\\world",
            b"hello_world",
        ] {
            assert_eq!(words(raw, dialect), [raw]);
        }
    }
}

#[test]
fn numbers_keep_their_sign_and_win_by_longest_match() {
    for dialect in 1..=4 {
        assert_eq!(
            words(b"-1.2 12.34abc 1e-2", dialect),
            [b"-1.2".as_slice(), b"12.34", b"abc", b"1e-2"]
        );
        assert_eq!(words(b"123abc", dialect), [b"123abc".as_slice()]);
    }
    assert_eq!(
        words(b"+1.2 .12 1e+2 foo.12", 1),
        [b"1.2".as_slice(), b"12", b"1e", b"2", b"foo", b"12"]
    );
    assert_eq!(
        words(b"+1.2 .12 1e+2 foo.12", 2),
        [b"+1.2".as_slice(), b".12", b"1e+2", b"foo", b".12"]
    );
    assert_eq!(number_end(b"-foo", 0, 2), 0);
}

#[test]
fn exact_strings_have_independent_separators_and_escapes() {
    assert_eq!(
        exact_words(b"hello, world\nqworld $value").collect::<Vec<_>>(),
        [b"hello".as_slice(), b"world\nqworld", b"$value"]
    );
    assert_eq!(
        exact_words(br"hello\,world").collect::<Vec<_>>(),
        [br"hello\,world".as_slice()]
    );
    assert_eq!(
        exact_words(br"hello\\,world").collect::<Vec<_>>(),
        [br"hello\\".as_slice(), b"world"]
    );
    assert_eq!(unescape(br"hello\qworld"), br"hello\qworld".as_slice());
    assert_eq!(unescape(br"hello\\qworld"), br"hello\qworld".as_slice());
    assert_eq!(unescape(br"hello\\\,world"), b"hello,world".as_slice());
    assert_eq!(unescape(b"hello\nworld"), b"hello\nworld".as_slice());
}

#[test]
fn quote_boundaries_distinguish_exact_and_wildcard_escapes() {
    for raw in [
        br#""hello\"world""#.as_slice(),
        br#""hello\\"world""#,
        br#""hello\""#,
        br#"'hello world'"#,
    ] {
        assert_eq!(quoted_end(raw, 0), Some(raw.len()));
    }
    assert_eq!(quoted_end(b"\"hello\0world\"", 0), None);
    assert_eq!(quoted_end(b"'hello", 0), None);
    assert_eq!(words(b"'hello", 2), [b"hello".as_slice()]);
    assert_eq!(words(b"'hello world'", 1), [b"hello".as_slice(), b"world"]);
    for raw in [
        br#"w"hel*""#.as_slice(),
        br"w'hel*'",
        br#"*"hel"*"#,
        br#""hel"*"#,
    ] {
        assert_eq!(word_end(raw, 0, 2), raw.len());
    }
    let raw = br#"w"hello\\"world""#;
    assert_eq!(word_end(raw, 0, 2), 10);
    assert_eq!(word_end(br"w'hello", 0, 2), 1);
}
