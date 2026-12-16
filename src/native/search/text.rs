use super::invalid;
use std::{borrow::Cow, io};
pub(super) mod chinese;
mod language;
#[rustfmt::skip]
mod snowball;
mod tagalog;
pub use language::Language;

pub(super) fn phonetic(raw: &[u8]) -> Option<Vec<u8>> {
    // Double Metaphone is an ASCII algorithm. Preserve every input byte's
    // position while mapping non-ASCII bytes to an ignored ASCII character;
    // this also keeps its fixed-offset string slices on UTF-8 boundaries.
    let word = if raw.is_ascii() {
        Cow::Borrowed(std::str::from_utf8(raw).ok()?)
    } else {
        Cow::Owned(
            raw.iter()
                .map(|&byte| {
                    if byte.is_ascii() {
                        char::from(byte)
                    } else {
                        '?'
                    }
                })
                .collect::<String>(),
        )
    };
    let code = rphonetic::DoubleMetaphone::default()
        .double_metaphone(&word)
        .primary();
    if code.is_empty() {
        return None;
    }
    let mut term = Vec::with_capacity(code.len() + 1);
    term.push(b'<');
    term.extend_from_slice(code.as_bytes());
    Some(term)
}

/// Query and document tokenization share escaping and separator rules. In
/// particular, underscore belongs to a token and an escaped separator does too.
pub(super) fn separator(byte: u8) -> bool {
    byte == b' ' || byte == b'\t' || byte.is_ascii_punctuation() && !matches!(byte, b'_' | b'\\')
}

pub(super) fn unescape(raw: &[u8]) -> Cow<'_, [u8]> {
    if !raw
        .iter()
        .any(|byte| *byte == b'\\' || byte.is_ascii_control())
    {
        return Cow::Borrowed(raw);
    }
    let mut out = Vec::with_capacity(raw.len());
    let mut escaped = false;
    for &byte in raw {
        if byte == b'\\' && !escaped {
            escaped = true;
            continue;
        }
        if !byte.is_ascii_control() {
            out.push(byte);
        }
        escaped = false;
    }
    Cow::Owned(out)
}

fn token_span(raw: &[u8], at: &mut usize) -> Option<std::ops::Range<usize>> {
    if *at >= raw.len() {
        return None;
    }
    let start = *at;
    let mut escaped = false;
    while *at < raw.len() {
        let byte = raw[*at];
        if byte == 0 || separator(byte) && !escaped {
            break;
        }
        escaped = !escaped && byte == b'\\';
        *at += 1;
    }
    let end = *at;
    *at = if end == raw.len() || raw[end] == 0 {
        raw.len()
    } else {
        end + 1
    };
    Some(start..end)
}

fn ordinary_spans(raw: &[u8]) -> impl Iterator<Item = (Cow<'_, [u8]>, std::ops::Range<usize>)> {
    let mut at = 0;
    std::iter::from_fn(move || {
        loop {
            let span = token_span(raw, &mut at)?;
            let token = unescape(&raw[span.clone()]);
            if !token.is_empty() {
                return Some((token, span));
            }
        }
    })
}

pub(super) fn tokens(raw: &[u8]) -> impl Iterator<Item = Cow<'_, [u8]>> {
    ordinary_spans(raw).map(|(token, _)| token)
}

pub(super) fn spans(
    language: Language,
    raw: &[u8],
) -> impl Iterator<Item = (Cow<'_, [u8]>, std::ops::Range<usize>)> {
    let mut ordinary = ordinary_spans(raw);
    let mut chinese = (language == Language::Chinese).then(|| chinese::spans(raw));
    std::iter::from_fn(move || match &mut chinese {
        Some(chinese) => chinese
            .next()
            .map(|(token, range)| (Cow::Owned(token), range)),
        None => ordinary.next(),
    })
}

pub(super) fn tokens_for(language: Language, raw: &[u8]) -> impl Iterator<Item = Cow<'_, [u8]>> {
    let mut ordinary = tokens(raw);
    let mut chinese = (language == Language::Chinese).then(|| chinese::tokens(raw));
    std::iter::from_fn(move || match &mut chinese {
        Some(chinese) => chinese.next().map(Cow::Owned),
        None => ordinary.next(),
    })
}

pub(super) fn stemmer(language: &str) -> io::Result<Language> {
    Language::parse(language.as_bytes()).ok_or_else(|| invalid("SEARCH_ADD_ARGS Invalid language"))
}
pub(super) fn lowercase(term: &[u8]) -> Vec<u8> {
    std::str::from_utf8(term).map_or_else(
        |_| term.to_ascii_lowercase(),
        |s| s.to_lowercase().into_bytes(),
    )
}
pub fn default_stopwords() -> Vec<Vec<u8>> {
    b"a is the an and are as at be but by for if in into it no not of on or such that their then there these they this to was will with".split(u8::is_ascii_whitespace).map(<[u8]>::to_vec).collect()
}
pub(super) fn stem(stemmer: &Language, token: &[u8]) -> Option<Vec<u8>> {
    let s = std::str::from_utf8(token).ok()?;
    let stem = stemmer.stem(s)?;
    Some([b"+".as_slice(), stem.as_bytes()].concat())
}
