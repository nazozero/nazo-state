//! Boolean clauses over text, tag and numeric postings. Parsing is bounded
//! independently of corpus size; hit sets borrow document names.
use super::{FieldKind, SearchIndex, invalid};
use std::{collections::BTreeSet, io, ops::Bound};

type Names<'a> = BTreeSet<&'a [u8]>;
type Selection<'a> = Option<Names<'a>>;
pub(super) fn numeric_key(value: f64) -> u64 {
    let bits = if value == 0. { 0 } else { value.to_bits() };
    if bits >> 63 != 0 {
        !bits
    } else {
        bits ^ (1 << 63)
    }
}

impl SearchIndex {
    pub(super) fn filter(&self, q: &[u8]) -> io::Result<Selection<'_>> {
        if q.len() > 64 * 1024 {
            return Err(invalid("ERR search expression exceeds limit"));
        }
        let mut p = Parser {
            idx: self,
            q,
            at: 0,
            operations: 0,
        };
        let result = p.or(0)?;
        p.space();
        if p.at != q.len() {
            return Err(invalid("ERR unexpected search token"));
        }
        Ok(result)
    }
    fn numbers(&self, i: usize, range: &[u8]) -> io::Result<Names<'_>> {
        let error = || invalid("ERR invalid numeric range");
        let mut bounds = range
            .split(u8::is_ascii_whitespace)
            .filter(|s| !s.is_empty());
        let mut bound = || -> io::Result<_> {
            let raw = bounds.next().ok_or_else(error)?;
            let s = raw.strip_prefix(b"(").unwrap_or(raw);
            let v = std::str::from_utf8(s)
                .ok()
                .and_then(|s| s.parse::<f64>().ok())
                .filter(|n| !n.is_nan())
                .ok_or_else(error)?;
            Ok((numeric_key(v), raw.len() == s.len()))
        };
        let (lo, inc_lo) = bound()?;
        let (hi, inc_hi) = bound()?;
        if bounds.next().is_some() {
            return Err(error());
        }
        if lo > hi || (lo == hi && !(inc_lo && inc_hi)) {
            return Ok(Names::new());
        }
        let b = |n, inclusive| {
            if inclusive {
                Bound::Included((i, n))
            } else {
                Bound::Excluded((i, n))
            }
        };
        Ok(self
            .data
            .numbers
            .range((b(lo, inc_lo), b(hi, inc_hi)))
            .flat_map(|(_, rows)| rows.iter().map(Vec::as_slice))
            .collect())
    }
    fn extend_terms<'a>(&'a self, i: usize, term: &[u8], names: &mut Names<'a>) {
        let term = term.trim_ascii().to_ascii_lowercase();
        if let Some(prefix) = term.strip_suffix(b"*") {
            for ((field, word), rows) in self.data.terms.range((i, prefix.to_vec())..) {
                if *field != i || !word.starts_with(prefix) {
                    break;
                }
                names.extend(rows.iter().map(Vec::as_slice));
            }
        } else if let Some(rows) = self.data.terms.get(&(i, term)) {
            names.extend(rows.iter().map(Vec::as_slice));
        }
    }
    fn atom(&self, word: &[u8]) -> io::Result<Selection<'_>> {
        if word == b"*" {
            return Ok(None);
        }
        let mut names = Names::new();
        if let Some(selector) = word.strip_prefix(b"@") {
            let pos = selector
                .iter()
                .position(|b| *b == b':')
                .ok_or_else(|| invalid("ERR missing field expression"))?;
            let i = self.field(&selector[..pos])?;
            let term = &selector[pos + 1..];
            if let Some(v) = term.strip_prefix(b"[").and_then(|v| v.strip_suffix(b"]")) {
                return self.numbers(i, v).map(Some);
            }
            if let Some(v) = term.strip_prefix(b"{").and_then(|v| v.strip_suffix(b"}")) {
                for token in v.split(|b| *b == b'|') {
                    self.extend_terms(i, token, &mut names);
                }
            } else {
                if term.is_empty() || term.iter().any(|c| b"{}[]\x22".contains(c)) {
                    return Err(invalid("ERR invalid field expression"));
                }
                self.extend_terms(i, term, &mut names);
            }
        } else {
            let base = word.strip_suffix(b"*").unwrap_or(word);
            if base.is_empty() || base.iter().any(u8::is_ascii_punctuation) {
                return Err(invalid("ERR unsupported search expression"));
            }
            for (i, f) in self.schema.fields.iter().enumerate() {
                if matches!(f.kind, FieldKind::Text) {
                    self.extend_terms(i, word, &mut names);
                }
            }
        }
        Ok(Some(names))
    }
}

struct Parser<'a, 'b> {
    idx: &'a SearchIndex,
    q: &'b [u8],
    at: usize,
    operations: usize,
}
impl<'a> Parser<'a, '_> {
    fn space(&mut self) {
        while self.q.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }
    fn or(&mut self, depth: usize) -> io::Result<Selection<'a>> {
        let mut a = self.and(depth)?;
        while self.q.get(self.at) == Some(&b'|') {
            self.at += 1;
            let b = self.and(depth)?;
            if let (Some(lhs), Some(rhs)) = (&mut a, b) {
                lhs.extend(rhs);
            } else {
                a = None;
            }
        }
        Ok(a)
    }
    fn and(&mut self, depth: usize) -> io::Result<Selection<'a>> {
        self.space();
        let mut a = self.item(depth)?;
        self.space();
        while !matches!(self.q.get(self.at), None | Some(b'|' | b')')) {
            let b = self.item(depth)?;
            if let Some(rhs) = b {
                if let Some(lhs) = &mut a {
                    lhs.retain(|k| rhs.contains(k));
                } else {
                    a = Some(rhs);
                }
            }
            self.space();
        }
        Ok(a)
    }
    fn item(&mut self, depth: usize) -> io::Result<Selection<'a>> {
        self.space();
        self.operations += 1;
        if depth > 64 || self.operations > 4096 {
            return Err(invalid("ERR search expression exceeds limit"));
        }
        if self.q.get(self.at) == Some(&b'-') {
            self.at += 1;
            let selected = self.item(depth + 1)?;
            return Ok(Some(if let Some(exclude) = selected {
                self.idx
                    .data
                    .docs
                    .keys()
                    .map(Vec::as_slice)
                    .filter(|n| !exclude.contains(n))
                    .collect()
            } else {
                Names::new()
            }));
        }
        if self.q.get(self.at) == Some(&b'(') {
            self.at += 1;
            let selection = self.or(depth + 1)?;
            if self.q.get(self.at) != Some(&b')') {
                return Err(invalid("ERR missing closing parenthesis"));
            }
            self.at += 1;
            return Ok(selection);
        }
        let start = self.at;
        let mut close = None;
        while let Some(&c) = self.q.get(self.at) {
            if let Some(end) = close {
                if c == end {
                    close = None;
                }
            } else {
                match c {
                    b'[' => close = Some(b']'),
                    b'{' => close = Some(b'}'),
                    b'|' | b')' | b'(' => break,
                    v if v.is_ascii_whitespace() => break,
                    _ => {}
                }
            }
            self.at += 1;
        }
        if self.at == start || close.is_some() {
            return Err(invalid("ERR invalid search expression"));
        }
        self.idx.atom(&self.q[start..self.at])
    }
}
