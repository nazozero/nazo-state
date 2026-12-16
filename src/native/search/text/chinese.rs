//! Dictionary-guided Chinese segmentation, with the four MMSEG tie breakers.
//! The compiled tables are borrowed directly from the binary.
use std::borrow::Cow;

const WORDS: &[u8] = include_bytes!("chinese/words.bin");
const TRADITIONAL: &[u8] = include_bytes!("chinese/traditional.bin");

fn entry<const N: usize>(table: &[u8], scalar: u16) -> [u8; N] {
    let [hi, lo] = scalar.to_be_bytes();
    let page = table[hi as usize] as usize;
    let at = 256 + (page * 256 + lo as usize) * N;
    table[at..at + N].try_into().unwrap()
}

// One direct lookup for the first character, then a sorted run per suffix
// length. The generator verifies that class IDs cannot alias a CJK scalar.
fn bucket(id: u16) -> &'static [u8] {
    let base = 4 + u32::from_le_bytes(WORDS[..4].try_into().unwrap()) as usize;
    let offset = u32::from_le_bytes(entry(&WORDS[4..], id)) as usize;
    if offset == 0 {
        &[]
    } else {
        &WORDS[base + offset..]
    }
}

fn frequency(group: &[u8]) -> u32 {
    group
        .first_chunk()
        .copied()
        .map(u32::from_le_bytes)
        .unwrap_or(0)
}

fn contains(rows: &mut &[u8], key: &[u8]) -> bool {
    let count = u16::from_le_bytes(rows[..2].try_into().unwrap()) as usize;
    let (run, rest) = rows[2..].split_at(count * key.len());
    *rows = rest;
    let mut range = 0..count;
    while range.start < range.end {
        let mid = (range.start + range.end) / 2;
        let at = mid * key.len();
        match run[at..at + key.len()].cmp(key) {
            std::cmp::Ordering::Equal => return true,
            std::cmp::Ordering::Less => range.start = mid + 1,
            std::cmp::Ordering::Greater => range.end = mid,
        }
    }
    false
}

fn auxiliary(kind: u16, key: &[u8]) -> bool {
    let group = bucket(kind);
    if key.is_empty() || key.len() > group[4] as usize {
        return false;
    }
    let mut rows = &group[5..];
    for width in 1..key.len() {
        let count = u16::from_le_bytes(rows[..2].try_into().unwrap()) as usize;
        rows = &rows[2 + count * width..];
    }
    contains(&mut rows, key)
}

fn normalized(raw: &[u8]) -> Cow<'_, str> {
    let raw = &raw[..raw.iter().position(|b| *b == 0).unwrap_or(raw.len())];
    fn simple(c: char) -> char {
        let Ok(scalar) = u16::try_from(c as u32) else {
            return c;
        };
        let mapped = u16::from_le_bytes(entry(TRADITIONAL, scalar));
        if mapped == 0 {
            c
        } else {
            char::from_u32(mapped as u32).unwrap_or(c)
        }
    }
    if let Ok(value) = std::str::from_utf8(raw)
        && value.chars().all(|c| c as u32 <= 0xffff)
    {
        if value.chars().all(|c| simple(c) == c) {
            return Cow::Borrowed(value);
        }
        return Cow::Owned(value.chars().map(simple).collect());
    }
    // Friso's input codec is limited to BMP scalars. Keep its byte advancement
    // explicit and bounded, without reading beyond the supplied input or
    // constructing invalid UTF-8. This branch is never used for BMP UTF-8.
    let mut out = String::with_capacity(raw.len());
    let mut at = 0;
    while let Some(&first) = raw.get(at) {
        let point = match first.leading_ones() {
            0 | 1 => first as u32,
            2 => match raw.get(at + 1) {
                Some(&second) => ((first as u32 & 31) << 6) | (second as u32 & 63),
                None => break,
            },
            3 => match raw.get(at + 1..at + 3) {
                Some(bytes) => {
                    ((first as u32 & 15) << 12)
                        | ((bytes[0] as u32 & 63) << 6)
                        | (bytes[1] as u32 & 63)
                }
                None => break,
            },
            _ => 0,
        };
        let character = simple(char::from_u32(point).unwrap_or('\u{fffd}'));
        at += character.len_utf8();
        out.push(character);
    }
    Cow::Owned(out)
}

fn chinese(c: char) -> bool {
    matches!(c as u32, 0x4e00..=0x9fbf | 0x2e80..=0x2eff | 0x2f00..=0x2fdf |
        0x31c0..=0x31ef | 0x3300..=0x33ff | 0x4dc0..=0x4dff | 0xf900..=0xfaff | 0xfe30..=0xfe4f)
}
fn space(c: char) -> bool {
    c == ' ' || c == '\u{3000}'
}
fn latin(c: char) -> Option<u8> {
    let c = match c as u32 {
        0xff10..=0xff19 | 0xff21..=0xff3a | 0xff41..=0xff5a => c as u32 - 65248,
        other => other,
    };
    (c < 128 && (c as u8).is_ascii_alphanumeric()).then_some((c as u8).to_ascii_lowercase())
}
fn separator(byte: u8) -> bool {
    byte == b' ' || byte == b'\t' || byte.is_ascii_punctuation() && !matches!(byte, b'_' | b'\\')
}

#[derive(Clone, Copy, Default)]
struct Word {
    len: usize,
    frequency: u32,
}
struct Matches {
    words: [Word; 5],
    len: usize,
}
impl Matches {
    fn iter(&self) -> impl Iterator<Item = Word> + '_ {
        self.words[..self.len].iter().copied()
    }
}

fn matches(text: &str) -> Matches {
    let mut found = Matches {
        words: [Word::default(); 5],
        len: 0,
    };
    let mut chars = text.char_indices();
    let Some((_, first)) = chars.next().filter(|(_, c)| chinese(*c)) else {
        return found;
    };
    let group = bucket(first as u16);
    let frequency = frequency(group);
    if frequency == 0 {
        return found;
    }
    found.words[0] = Word {
        len: first.len_utf8(),
        frequency,
    };
    found.len = 1;
    let mut suffix = [0; 8];
    let mut rows = &group[5..];
    for (i, (at, c)) in chars.take(4.min(group[4] as usize / 2)).enumerate() {
        if !chinese(c) {
            break;
        }
        suffix[i * 2..i * 2 + 2].copy_from_slice(&(c as u16).to_be_bytes());
        if contains(&mut rows, &suffix[..i * 2 + 2]) {
            found.words[found.len] = Word {
                len: at + c.len_utf8(),
                frequency: 0,
            };
            found.len += 1;
        }
    }
    found
}

#[derive(Clone, Copy)]
struct Chunk {
    first: Word,
    length: usize,
    average: f32,
    variance: f32,
    freedom: f32,
}
impl Chunk {
    fn new(words: &[Word]) -> Self {
        let length = words.iter().map(|word| word.len).sum();
        let average = length as f32 / words.len() as f32;
        let variance = words
            .iter()
            .map(|word| (word.len as f32 - average).powi(2))
            .sum::<f32>()
            / words.len() as f32;
        let freedom = words
            .iter()
            .filter(|word| matches!(word.len, 2 | 3))
            .map(|word| f64::from(word.frequency as f32).ln() as f32)
            .sum();
        Self {
            first: words[0],
            length,
            average,
            variance,
            freedom,
        }
    }
    fn better_than(self, other: Self) -> bool {
        self.length > other.length
            || self.length == other.length
                && (self.average > other.average
                    || self.average == other.average
                        && (self.variance < other.variance
                            || self.variance == other.variance && self.freedom > other.freedom))
    }
}

fn segment(text: &str) -> usize {
    let first = matches(text);
    if first.len == 1 {
        return first.words[0].len;
    }
    let mut best: Option<Chunk> = None;
    let mut accept = |words: &[Word]| {
        let chunk = Chunk::new(words);
        if best.is_none_or(|best| chunk.better_than(best)) {
            best = Some(chunk);
        }
    };
    for one in first.iter() {
        let second = matches(&text[one.len..]);
        if second.len == 0 {
            accept(&[one]);
            continue;
        }
        for two in second.iter() {
            let third = matches(&text[one.len + two.len..]);
            if third.len == 0 {
                accept(&[one, two]);
            } else {
                for three in third.iter() {
                    accept(&[one, two, three]);
                }
            }
        }
    }
    best.map_or_else(
        || text.chars().next().map_or(0, char::len_utf8),
        |chunk| chunk.first.len,
    )
}

struct Token {
    start: usize,
    term: Vec<u8>,
    end: usize,
    skip: bool,
    punctuation: bool,
}

pub struct Tokens<'a> {
    text: Cow<'a, str>,
    at: usize,
    pending: Option<Token>,
}
pub fn tokens(raw: &[u8]) -> Tokens<'_> {
    Tokens {
        text: normalized(raw),
        at: 0,
        pending: None,
    }
}
impl Tokens<'_> {
    fn latin(&mut self) -> Token {
        let start = self.at;
        let mut term = Vec::new();
        let mut whitespace = false;
        let mut cjk = false;
        while let Some(c) = self.text[self.at..].chars().next() {
            if space(c) {
                whitespace = true;
                break;
            }
            let next = if let Some(letter) = latin(c) {
                letter
            } else if c.is_ascii() && b"@%.#&+".contains(&(c as u8)) {
                c as u8
            } else {
                cjk = chinese(c);
                break;
            };
            if self.at - start + c.len_utf8() >= 64 {
                break;
            }
            term.push(next);
            self.at += c.len_utf8();
        }
        let mut english_punctuation = false;
        while term
            .last()
            .is_some_and(|c| c.is_ascii_punctuation() && *c != b'%')
        {
            if auxiliary(10, &term) {
                english_punctuation = true;
                break;
            }
            term.pop();
            self.at -= 1;
        }
        if whitespace || self.at == self.text.len() {
            return Token {
                start,
                term,
                end: self.at,
                skip: false,
                punctuation: false,
            };
        }
        if cjk {
            let mut mixed = term.clone();
            let mut found = None;
            for (at, c) in self.text[self.at..].char_indices().take(2) {
                if space(c) {
                    break;
                }
                let mut bytes = [0; 4];
                mixed.extend_from_slice(c.encode_utf8(&mut bytes).as_bytes());
                if auxiliary(2, &mixed) {
                    found = Some((mixed.clone(), self.at + at + c.len_utf8()));
                }
            }
            if let Some((mixed, end)) = found {
                self.at = end;
                return Token {
                    start,
                    term: mixed,
                    end,
                    skip: false,
                    punctuation: false,
                };
            }
            if english_punctuation {
                return Token {
                    start,
                    term,
                    end: self.at,
                    skip: true,
                    punctuation: false,
                };
            }
        }
        let numeric = !term.is_empty()
            && (term.iter().all(u8::is_ascii_digit)
                || term.first() != Some(&b'.')
                    && term.last() != Some(&b'.')
                    && term[1..].iter().filter(|c| **c == b'.').count() == 1
                    && term[1..].iter().all(|c| c.is_ascii_digit() || *c == b'.'));
        if !english_punctuation
            && numeric
            && let Some(c) = self.text[self.at..].chars().next()
        {
            let end = self.at + c.len_utf8();
            if auxiliary(1, &self.text.as_bytes()[self.at..end]) {
                term.extend_from_slice(&self.text.as_bytes()[self.at..end]);
                self.at = end;
            }
        }
        Token {
            start,
            term,
            end: self.at,
            skip: false,
            punctuation: false,
        }
    }

    fn raw_next(&mut self) -> Option<Token> {
        if let Some(token) = self.pending.take() {
            return Some(token);
        }
        loop {
            let start = self.at;
            let c = self.text[self.at..].chars().next()?;
            if latin(c).is_some() {
                return Some(self.latin());
            }
            if chinese(c) && frequency(bucket(c as u16)) != 0 {
                self.at += segment(&self.text[self.at..]);
                let end = self.at;
                let mut term = self.text.as_bytes()[start..end].to_vec();
                if self
                    .text
                    .as_bytes()
                    .get(self.at)
                    .is_some_and(u8::is_ascii_alphanumeric)
                {
                    let next = self.latin();
                    let mut mixed = term.clone();
                    mixed.extend_from_slice(&next.term);
                    if auxiliary(3, &mixed) {
                        term = mixed;
                    } else {
                        self.pending = Some(next);
                    }
                }
                return Some(Token {
                    start,
                    term,
                    end: if self.pending.is_some() { end } else { self.at },
                    skip: false,
                    punctuation: false,
                });
            }
            self.at += c.len_utf8();
            if c == '\\' || c.is_ascii_punctuation() || chinese(c) {
                return Some(Token {
                    start,
                    term: self.text.as_bytes()[start..self.at].to_vec(),
                    end: self.at,
                    skip: false,
                    punctuation: true,
                });
            }
        }
    }
}
impl Tokens<'_> {
    /// Span in normalized input. The optional public span visitor translates
    /// width-changing normalization back to original byte boundaries.
    fn next_with_normalized_span(&mut self) -> Option<(Vec<u8>, std::ops::Range<usize>)> {
        let mut escaped: Option<(Vec<u8>, std::ops::Range<usize>)> = None;
        loop {
            let Some(token) = self.raw_next() else {
                return escaped;
            };
            if token.skip {
                continue;
            }
            let raw = self.text.as_bytes();
            if token.punctuation
                && !(token.term == b"\\" && raw.get(token.end).is_some_and(|b| separator(*b)))
            {
                continue;
            }
            let escape = if token.punctuation {
                Some(token.end)
            } else if raw.get(token.end) == Some(&b'\\')
                && raw.get(token.end + 1).is_some_and(|b| separator(*b))
            {
                Some(token.end + 1)
            } else {
                None
            };
            if let Some(at) = escape {
                let (buffer, span) =
                    escaped.get_or_insert_with(|| (Vec::new(), token.start..token.end));
                if !token.punctuation {
                    buffer
                        .extend_from_slice(&token.term[..token.term.len().min(256 - buffer.len())]);
                }
                if buffer.len() < 256 {
                    buffer.push(raw[at]);
                    self.at = at + 1;
                    span.end = self.at;
                } else {
                    return escaped;
                }
                if raw.get(self.at).is_none_or(|b| separator(*b)) {
                    return escaped;
                }
                continue;
            }
            if let Some((mut buffer, mut span)) = escaped {
                buffer.extend_from_slice(&token.term[..token.term.len().min(256 - buffer.len())]);
                span.end = token.end;
                return Some((buffer, span));
            }
            return Some((token.term, token.start..token.end));
        }
    }
}
impl Iterator for Tokens<'_> {
    type Item = Vec<u8>;
    fn next(&mut self) -> Option<Self::Item> {
        self.next_with_normalized_span().map(|(term, _)| term)
    }
}

/// Token spans are computed only for presentation. The ordinary iterator keeps
/// its original allocation behavior and does not build a character map.
pub fn spans(raw: &[u8]) -> impl Iterator<Item = (Vec<u8>, std::ops::Range<usize>)> + '_ {
    let mut tokens = tokens(raw);
    let utf8 = std::str::from_utf8(raw).ok();
    let mut changes = Vec::new();
    if let Some(text) = utf8.filter(|text| text.chars().all(|c| c as u32 <= 0xffff)) {
        let mut removed = 0;
        for (at, character) in text.char_indices() {
            if matches!(character, '\u{2025}' | '\u{2027}') {
                removed += 1;
                changes.push((at + character.len_utf8() - removed, removed));
            }
        }
    }
    std::iter::from_fn(move || {
        let (term, mut span) = tokens.next_with_normalized_span()?;
        let source = |offset: usize| {
            let count = changes.partition_point(|&(end, _)| end <= offset);
            (offset + count.checked_sub(1).map_or(0, |i| changes[i].1)).min(raw.len())
        };
        span.start = source(span.start);
        span.end = source(span.end);
        if let Some(text) = utf8 {
            while !text.is_char_boundary(span.start) {
                span.start -= 1;
            }
            while !text.is_char_boundary(span.end) {
                span.end += 1;
            }
        }
        Some((term, span))
    })
}

#[cfg(test)]
mod span_tests {
    #[test]
    fn spans_follow_original_utf8_after_width_changes() {
        let values: Vec<_> = super::spans("‥北京‧上海ＡＢＣ".as_bytes()).collect();
        assert_eq!(
            values,
            vec![
                ("北京".as_bytes().to_vec(), 3..9),
                ("上海".as_bytes().to_vec(), 12..18),
                (b"abc".to_vec(), 18..27),
            ]
        );
    }
}
