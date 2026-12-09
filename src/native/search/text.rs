use super::invalid;
use rust_stemmers::{Algorithm, Stemmer};
use std::{borrow::Cow, io};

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

pub(super) fn tokens(raw: &[u8]) -> impl Iterator<Item = Cow<'_, [u8]>> {
    struct Tokens<'a>(&'a [u8]);
    impl<'a> Iterator for Tokens<'a> {
        type Item = Cow<'a, [u8]>;
        fn next(&mut self) -> Option<Self::Item> {
            loop {
                if self.0.is_empty() {
                    return None;
                }
                let mut end = 0;
                let mut escaped = false;
                while end < self.0.len() {
                    let byte = self.0[end];
                    if byte == 0 || separator(byte) && !escaped {
                        break;
                    }
                    escaped = !escaped && byte == b'\\';
                    end += 1;
                }
                let token = &self.0[..end];
                self.0 = if end == self.0.len() || self.0[end] == 0 {
                    &[]
                } else {
                    &self.0[end + 1..]
                };
                let token = unescape(token);
                if !token.is_empty() {
                    return Some(token);
                }
            }
        }
    }
    Tokens(raw)
}

pub(super) fn stemmer(language: &str) -> io::Result<Stemmer> {
    let algorithm = match language.to_ascii_lowercase().as_str() {
        "arabic" => Algorithm::Arabic,
        "danish" => Algorithm::Danish,
        "dutch" => Algorithm::Dutch,
        "english" => Algorithm::English,
        "finnish" => Algorithm::Finnish,
        "french" => Algorithm::French,
        "german" => Algorithm::German,
        "greek" => Algorithm::Greek,
        "hungarian" => Algorithm::Hungarian,
        "italian" => Algorithm::Italian,
        "norwegian" => Algorithm::Norwegian,
        "portuguese" => Algorithm::Portuguese,
        "romanian" => Algorithm::Romanian,
        "russian" => Algorithm::Russian,
        "spanish" => Algorithm::Spanish,
        "swedish" => Algorithm::Swedish,
        "tamil" => Algorithm::Tamil,
        "turkish" => Algorithm::Turkish,
        _ => return Err(invalid("SEARCH_ADD_ARGS Invalid language")),
    };
    Ok(Stemmer::create(algorithm))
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
pub(super) fn stem(stemmer: &Stemmer, token: &[u8]) -> Option<Vec<u8>> {
    let s = std::str::from_utf8(token).ok()?;
    let stem = stemmer.stem(s);
    (stem.len() >= 2).then(|| [b"+".as_slice(), stem.as_bytes()].concat())
}
