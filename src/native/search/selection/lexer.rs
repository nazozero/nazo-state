//! Borrow query tokens without applying the document tokenizer's escape rules.
//! Unquoted punctuation separates terms, except for query operators, numeric
//! literals, and escaped punctuation. Dialect 2 exact strings have their own
//! separators and normalization, including significant newlines and `\q`.
use std::borrow::Cow;

fn escape(raw: &[u8], at: usize) -> bool {
    raw.get(at) == Some(&b'\\')
        && raw
            .get(at + 1)
            .is_some_and(|c| c.is_ascii_punctuation() || c.is_ascii_whitespace())
}

fn ordinary(c: u8) -> bool {
    c == b'_' || !(c.is_ascii_punctuation() || c.is_ascii_control() || c.is_ascii_whitespace())
}

pub(super) fn term_end(raw: &[u8], mut at: usize) -> usize {
    while let Some(&c) = raw.get(at) {
        if escape(raw, at) {
            at += 2;
        } else if ordinary(c) {
            at += 1;
        } else {
            break;
        }
    }
    at
}

pub(super) fn number_end(raw: &[u8], start: usize, dialect: u8) -> usize {
    let mut at = start;
    if matches!(raw.get(at), Some(b'-' | b'+')) {
        at += 1;
    }
    let unsigned = at;
    if raw.get(at..at + 3).is_some_and(|word| {
        if dialect >= 2 {
            word.eq_ignore_ascii_case(b"inf")
        } else {
            word == b"inf"
        }
    }) {
        return at + 3;
    }
    if dialect == 1 && raw.get(start) == Some(&b'+') {
        return start;
    }
    while raw.get(at).is_some_and(u8::is_ascii_digit) {
        at += 1;
    }
    let integer = at;
    if raw.get(at) == Some(&b'.') {
        at += 1;
        let fraction = at;
        while raw.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        if dialect == 1 && (integer == unsigned || fraction == at) {
            at = integer;
        }
    }
    if at == unsigned || integer == unsigned && at == unsigned + 1 {
        return start;
    }
    let number = at;
    if matches!(raw.get(at), Some(b'e' | b'E')) {
        at += 1;
        if raw.get(at) == Some(&b'-') || dialect >= 2 && raw.get(at) == Some(&b'+') {
            at += 1;
        }
        let exponent = at;
        while raw.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        if exponent == at {
            at = number;
        }
    }
    at
}

/// Exact strings may consume a backslash followed by their quote, even after
/// another backslash. Choose the longest complete token, retaining an escaped
/// final quote as a possible terminator when no later terminator exists.
pub(super) fn quoted_end(raw: &[u8], start: usize) -> Option<usize> {
    let quote = *raw.get(start)?;
    if !matches!(quote, b'\'' | b'"') {
        return None;
    }
    let mut end = None;
    for at in start + 1..raw.len() {
        if raw[at] == 0 {
            break;
        }
        if raw[at] == quote {
            end = Some(at + 1);
            if raw[at - 1] != b'\\' {
                break;
            }
        }
    }
    end
}

fn wildcard_end(raw: &[u8], start: usize) -> Option<usize> {
    if raw.get(start) != Some(&b'w') {
        return None;
    }
    let quote = *raw.get(start + 1)?;
    if !matches!(quote, b'\'' | b'"') {
        return None;
    }
    let mut at = start + 2;
    while let Some(&c) = raw.get(at) {
        if c == 0 {
            return None;
        }
        if c == quote {
            return (at > start + 2).then_some(at + 1);
        }
        at += if c == b'\\' { 2 } else { 1 };
    }
    None
}

fn primitive_end(raw: &[u8], start: usize, dialect: u8) -> usize {
    if dialect >= 2 && raw.get(start) == Some(&b'$') {
        let end = term_end(raw, start + 1);
        if end > start + 1 { end } else { start }
    } else {
        term_end(raw, start).max(number_end(raw, start, dialect))
    }
}

pub(super) fn word_end(raw: &[u8], start: usize, dialect: u8) -> usize {
    if dialect >= 2
        && let Some(end) = wildcard_end(raw, start)
    {
        return end;
    }
    let mut at = start;
    if raw.get(at) == Some(&b'%') {
        while raw.get(at) == Some(&b'%') {
            at += 1;
        }
        at = primitive_end(raw, at, dialect);
        while raw.get(at) == Some(&b'%') {
            at += 1;
        }
        return at;
    }
    if raw.get(at) == Some(&b'*') {
        at += 1;
    }
    let body = at;
    at = primitive_end(raw, at, dialect);
    if dialect >= 2
        && let Some(end) = quoted_end(raw, body)
    {
        at = end;
    }
    if at > body && raw.get(at) == Some(&b'*') {
        at += 1;
    }
    at
}

pub(super) fn skip(raw: &[u8], mut at: usize, dialect: u8) -> usize {
    while let Some(&c) = raw.get(at) {
        if ordinary(c)
            || escape(raw, at)
            || b"|(){}:;-~*%[]\"".contains(&c)
            || raw.get(at..at + 2) == Some(b"=>")
            || matches!(c, b'.' | b'+') && number_end(raw, at, dialect) != at
            || c == b'\'' && dialect >= 2 && quoted_end(raw, at).is_some()
            || matches!(c, b'@' | b'$')
                && (raw.get(at + 1).is_some_and(|&c| ordinary(c)) || escape(raw, at + 1))
        {
            break;
        }
        at += 1;
    }
    at
}

/// EXACT uses space/tab and punctuation separators, with `$`, `_` and `\`
/// retained. A backslash protects the next byte from separation; this does not
/// mean that normalization will remove it before an ordinary letter.
pub(super) fn exact_words(raw: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut at = 0;
    std::iter::from_fn(move || {
        loop {
            let start = at;
            let mut escaped = false;
            while let Some(&c) = raw.get(at) {
                if c == 0 {
                    let end = at;
                    at = raw.len();
                    return (end != start).then_some(&raw[start..end]);
                }
                if !escaped
                    && (matches!(c, b' ' | b'\t')
                        || c.is_ascii_punctuation() && !b"$_\\".contains(&c))
                {
                    break;
                }
                escaped = !escaped && c == b'\\';
                at += 1;
            }
            let end = at;
            if at < raw.len() {
                at += 1;
            }
            if end > start {
                return Some(&raw[start..end]);
            }
            if at == raw.len() {
                return None;
            }
        }
    })
}

pub(super) fn unescape(raw: &[u8]) -> Cow<'_, [u8]> {
    let raw = &raw[..raw.iter().position(|c| *c == 0).unwrap_or(raw.len())];
    let Some(first) = (0..raw.len()).find(|&at| escape(raw, at)) else {
        return Cow::Borrowed(raw);
    };
    let mut value = Vec::with_capacity(raw.len());
    value.extend_from_slice(&raw[..first]);
    for at in first..raw.len() {
        if !escape(raw, at) {
            value.push(raw[at]);
        }
    }
    Cow::Owned(value)
}

#[cfg(test)]
mod tests {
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
}
