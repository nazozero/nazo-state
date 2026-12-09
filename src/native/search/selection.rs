//! Boolean clauses over text, tag and numeric postings. Parsing is bounded
//! independently of corpus size; hit sets borrow document names.
use super::{FieldKind, SearchIndex, invalid, text};
use std::{collections::BTreeSet, io, ops::Bound};

type Names<'a> = BTreeSet<&'a [u8]>;
pub(super) type ScoreTerms = Vec<Option<(usize, Vec<u8>)>>;
pub(super) struct QueryPlan<'a> {
    pub hits: Option<Names<'a>>,
    pub scoring: ScoreTerms,
}

enum Selection<'a> {
    Ignore,
    All,
    Rows(Names<'a>),
}
impl<'a> Selection<'a> {
    fn and(self, rhs: Self) -> Self {
        match (self, rhs) {
            (Self::Ignore, b) | (Self::All, b) => b,
            (a, Self::Ignore) | (a, Self::All) => a,
            (Self::Rows(mut a), Self::Rows(b)) => {
                a.retain(|k| b.contains(k));
                Self::Rows(a)
            }
        }
    }
    fn or(self, rhs: Self) -> Self {
        match (self, rhs) {
            (Self::Ignore, b) => b,
            (a, Self::Ignore) => a,
            (Self::All, _) | (_, Self::All) => Self::All,
            (Self::Rows(mut a), Self::Rows(b)) => {
                a.extend(b);
                Self::Rows(a)
            }
        }
    }
}

pub(super) fn numeric_key(value: f64) -> u64 {
    let bits = if value == 0. { 0 } else { value.to_bits() };
    if bits >> 63 != 0 {
        !bits
    } else {
        bits ^ (1 << 63)
    }
}

impl SearchIndex {
    pub(super) fn filter(&self, q: &[u8]) -> io::Result<QueryPlan<'_>> {
        if q.len() > 64 * 1024 {
            return Err(invalid("ERR search expression exceeds limit"));
        }
        let mut p = Parser {
            idx: self,
            q,
            at: 0,
            operations: 0,
            scope: None,
            scoring: Vec::new(),
        };
        let result = p.or(0)?;
        p.space();
        if p.at != q.len() {
            return Err(invalid("ERR unexpected search token"));
        }
        let hits = match result {
            Selection::All => None,
            Selection::Ignore => Some(Names::new()),
            Selection::Rows(rows) => Some(rows),
        };
        Ok(QueryPlan {
            hits,
            scoring: p.scoring,
        })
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
    fn extend_terms<'a>(
        &'a self,
        i: usize,
        term: &[u8],
        names: &mut Names<'a>,
        scoring: &mut ScoreTerms,
    ) {
        let field = &self.schema.fields[i];
        if field.options.noindex {
            return;
        }
        let term = if field.options.case_sensitive {
            term.trim_ascii().to_vec()
        } else {
            text::lowercase(term.trim_ascii())
        };
        if matches!(field.kind, FieldKind::Text) && self.stopwords.contains(&term) {
            return;
        }
        if let Some(prefix) = term.strip_suffix(b"*") {
            for ((field, word), rows) in self.data.terms.range((i, prefix.to_vec())..) {
                if *field != i || !word.starts_with(prefix) {
                    break;
                }
                if matches!(self.schema.fields[i].kind, FieldKind::Text) {
                    scoring.push(Some((i, word.clone())));
                }
                names.extend(rows.iter().map(Vec::as_slice));
            }
        } else {
            let mut terms = BTreeSet::from([term.as_slice()]);
            let stem;
            if matches!(field.kind, FieldKind::Text) {
                if let Some(groups) = self.synonym_groups.get(&term) {
                    for &i in groups {
                        terms.extend(self.schema.synonyms[i].1.iter().map(Vec::as_slice));
                    }
                }
                stem = (!field.options.nostem)
                    .then(|| text::stem(&self.stemmer, &term))
                    .flatten();
                if let Some(stem) = &stem {
                    terms.insert(stem);
                    terms.insert(&stem[1..]);
                }
            }
            for word in terms {
                if matches!(field.kind, FieldKind::Text) {
                    scoring.push(Some((i, word.to_vec())));
                }
                if let Some(rows) = self.data.terms.get(&(i, word.to_vec())) {
                    names.extend(rows.iter().map(Vec::as_slice));
                }
            }
        }
    }
    fn atom(
        &self,
        word: &[u8],
        scope: Option<usize>,
        scoring: &mut ScoreTerms,
    ) -> io::Result<Selection<'_>> {
        if word == b"*" {
            scoring.push(None);
            return Ok(Selection::All);
        }
        let mut names = Names::new();
        if let Some(selector) = word.strip_prefix(b"@") {
            let pos = selector
                .iter()
                .position(|b| *b == b':')
                .ok_or_else(|| invalid("ERR missing field expression"))?;
            let i = self.field(&selector[..pos])?;
            let term = &selector[pos + 1..];
            if matches!(self.schema.fields[i].kind, FieldKind::Text)
                && self.stopwords.contains(&text::lowercase(term))
            {
                return Ok(Selection::Ignore);
            }
            if let Some(v) = term.strip_prefix(b"[").and_then(|v| v.strip_suffix(b"]")) {
                return self.numbers(i, v).map(Selection::Rows);
            }
            if let Some(v) = term.strip_prefix(b"{").and_then(|v| v.strip_suffix(b"}")) {
                for token in v.split(|b| *b == b'|') {
                    self.extend_terms(i, token, &mut names, scoring);
                }
            } else {
                if term.is_empty() || term.iter().any(|c| b"{}[]\x22".contains(c)) {
                    return Err(invalid("ERR invalid field expression"));
                }
                self.extend_terms(i, term, &mut names, scoring);
            }
        } else {
            if self.stopwords.contains(&text::lowercase(word)) {
                return Ok(Selection::Ignore);
            }
            let base = word.strip_suffix(b"*").unwrap_or(word);
            if base.is_empty() || base.iter().any(u8::is_ascii_punctuation) {
                return Err(invalid("ERR unsupported search expression"));
            }
            for (i, f) in self.schema.fields.iter().enumerate() {
                if matches!(f.kind, FieldKind::Text) && scope.is_none_or(|field| field == i) {
                    self.extend_terms(i, word, &mut names, scoring);
                }
            }
        }
        Ok(Selection::Rows(names))
    }
}

struct Parser<'a, 'b> {
    idx: &'a SearchIndex,
    q: &'b [u8],
    at: usize,
    operations: usize,
    scope: Option<usize>,
    scoring: ScoreTerms,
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
            a = a.or(b);
        }
        Ok(a)
    }
    fn and(&mut self, depth: usize) -> io::Result<Selection<'a>> {
        self.space();
        let mut a = self.item(depth)?;
        self.space();
        while !matches!(self.q.get(self.at), None | Some(b'|' | b')')) {
            let b = self.item(depth)?;
            a = a.and(b);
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
        if self.q.get(self.at) == Some(&b'@')
            && let Some(colon) = self.q[self.at..].iter().position(|b| *b == b':')
        {
            let colon = colon + self.at;
            if self.q.get(colon + 1) == Some(&b'(') {
                let old = self.scope;
                self.scope = Some(self.idx.field(&self.q[self.at + 1..colon])?);
                self.at = colon + 2;
                let value = self.or(depth + 1)?;
                if self.q.get(self.at) != Some(&b')') {
                    return Err(invalid("ERR missing closing field group"));
                }
                self.scope = old;
                self.at += 1;
                return Ok(value);
            }
        }
        if self.q.get(self.at) == Some(&b'-') {
            self.at += 1;
            let selected = self.item(depth + 1)?;
            return Ok(match selected {
                Selection::Ignore => Selection::Ignore,
                Selection::All => Selection::Rows(Names::new()),
                Selection::Rows(exclude) => Selection::Rows(
                    self.idx
                        .data
                        .docs
                        .keys()
                        .map(Vec::as_slice)
                        .filter(|n| !exclude.contains(n))
                        .collect(),
                ),
            });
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
        self.idx
            .atom(&self.q[start..self.at], self.scope, &mut self.scoring)
    }
}
