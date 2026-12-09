use super::{Node, Term, TermKind, field_error};
use crate::native::search::{FieldKind, QueryOptions, SearchIndex, text};
use std::io;

pub(super) fn parse<'q>(
    idx: &SearchIndex,
    q: &'q [u8],
    options: QueryOptions,
) -> io::Result<Node<'q>> {
    if q.len() > 64 * 1024 {
        return Err(super::invalid("ERR search expression exceeds limit"));
    }
    let mut parser = Parser {
        idx,
        q,
        at: 0,
        operations: 0,
        options,
    };
    parser.space();
    if parser.at == q.len() {
        return Ok(Node::Empty);
    }
    let root = parser.or(0)?;
    parser.space();
    if parser.at != q.len() {
        return Err(parser.syntax(parser.at, &q[parser.at..parser.at + 1]));
    }
    Ok(root)
}

struct Parser<'i, 'q> {
    idx: &'i SearchIndex,
    q: &'q [u8],
    at: usize,
    operations: usize,
    options: QueryOptions,
}
impl<'q> Parser<'_, 'q> {
    fn syntax(&self, offset: usize, near: &[u8]) -> io::Error {
        field_error("Syntax error", offset, near)
    }
    fn space(&mut self) {
        while self.q.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }
    fn or(&mut self, depth: usize) -> io::Result<Node<'q>> {
        let first = self.and(depth)?;
        if self.q.get(self.at) != Some(&b'|') {
            return Ok(first);
        }
        let mut nodes = vec![first];
        while self.q.get(self.at) == Some(&b'|') {
            let separator = self.at;
            self.at += 1;
            self.space();
            if self.at == self.q.len() {
                let word = self.q[..separator]
                    .split(u8::is_ascii_whitespace)
                    .next_back()
                    .unwrap_or_default();
                return Err(self.syntax(separator, word));
            }
            nodes.push(self.and(depth)?);
        }
        Ok(Node::Or(nodes))
    }
    fn and(&mut self, depth: usize) -> io::Result<Node<'q>> {
        self.space();
        let first = self.item(depth)?;
        self.space();
        if matches!(self.q.get(self.at), None | Some(b'|' | b')')) {
            return Ok(first);
        }
        let mut nodes = vec![first];
        while !matches!(self.q.get(self.at), None | Some(b'|' | b')')) {
            nodes.push(self.item(depth)?);
            self.space();
        }
        nodes.retain(|node| !matches!(node, Node::Ignore));
        Ok(match nodes.len() {
            0 => Node::Ignore,
            1 => nodes.pop().unwrap(),
            _ => Node::And(nodes),
        })
    }
    fn item(&mut self, depth: usize) -> io::Result<Node<'q>> {
        self.space();
        self.operations += 1;
        if depth > 64 || self.operations > 4096 {
            return Err(super::invalid("ERR search expression exceeds limit"));
        }
        match self.q.get(self.at) {
            Some(b'-' | b'~') => {
                let optional = self.q[self.at] == b'~';
                self.at += 1;
                let child = Box::new(self.item(depth + 1)?);
                return Ok(if optional {
                    Node::Optional(child)
                } else {
                    Node::Not(child)
                });
            }
            Some(b'(') => {
                self.at += 1;
                let child = self.or(depth + 1)?;
                if self.q.get(self.at) != Some(&b')') {
                    return Err(self.syntax(self.at, b""));
                }
                self.at += 1;
                return Ok(child);
            }
            Some(b'"') => return self.phrase(),
            None | Some(b'|' | b')') => return Err(self.syntax(self.at, b"")),
            _ => {}
        }
        if let Some(node) = self.comparison()? {
            return Ok(node);
        }
        if self.q.get(self.at) == Some(&b'@') {
            return self.field(depth);
        }
        let start = self.at;
        let raw = self.word()?;
        let term = term(raw, start, self.options.dialect)?;
        if term.kind == TermKind::Word
            && !self.options.no_stopwords
            && self
                .idx
                .stopwords
                .contains(&text::lowercase(&text::unescape(term.raw)))
        {
            return Ok(Node::Ignore);
        }
        Ok(if raw == b"*" {
            Node::All
        } else {
            Node::Term(term)
        })
    }
    fn word(&mut self) -> io::Result<&'q [u8]> {
        let start = self.at;
        if self.q.get(start..start + 2) == Some(b"w'") {
            self.at += 2;
            while let Some(&byte) = self.q.get(self.at) {
                self.at += 1;
                if byte == b'\\' {
                    self.at = (self.at + 1).min(self.q.len());
                } else if byte == b'\'' {
                    return Ok(&self.q[start..self.at]);
                }
            }
            return Err(self.syntax(start, b"w"));
        }
        while let Some(&byte) = self.q.get(self.at) {
            if byte == b'\\' {
                self.at = (self.at + 2).min(self.q.len());
                continue;
            }
            if byte.is_ascii_whitespace() || b"|()\"".contains(&byte) {
                break;
            }
            self.at += 1;
        }
        if start == self.at {
            return Err(self.syntax(start, &self.q[start..start + 1]));
        }
        Ok(&self.q[start..self.at])
    }
    fn field(&mut self, depth: usize) -> io::Result<Node<'q>> {
        let start = self.at;
        self.at += 1;
        let name_start = self.at;
        while let Some(&byte) = self.q.get(self.at) {
            if byte == b'\\' {
                self.at = (self.at + 2).min(self.q.len());
                continue;
            }
            if byte == b':' {
                break;
            }
            if byte.is_ascii_whitespace() || b"(){}[]".contains(&byte) {
                return Err(self.syntax(start, &self.q[name_start..self.at]));
            }
            self.at += 1;
        }
        if self.q.get(self.at) != Some(&b':') {
            return Err(self.syntax(start, &self.q[name_start..self.at]));
        }
        let raw_names = &self.q[name_start..self.at];
        let mut fields = Vec::new();
        for raw in split(raw_names, b'|') {
            let name = text::unescape(raw);
            if let Some(i) = self
                .idx
                .schema
                .fields
                .iter()
                .position(|field| field.name == *name)
            {
                fields.push(i);
            } else if self.options.dialect >= 2 {
                return Err(field_error("Unknown field", start, &name));
            }
        }
        self.at += 1;
        let numeric = self.q.get(self.at) == Some(&b'[');
        let tag = self.q.get(self.at) == Some(&b'{');
        if numeric || tag {
            let end = if numeric { b']' } else { b'}' };
            let raw_start = self.at + 1;
            self.at += 1;
            while self.q.get(self.at).is_some_and(|&byte| byte != end) {
                if self.q[self.at] == b'\\' {
                    self.at += 1;
                }
                self.at += 1;
            }
            if self.at >= self.q.len() {
                return Err(self.syntax(start, raw_names));
            }
            let raw = &self.q[raw_start..self.at];
            self.at += 1;
            let Some(&field) = fields.first() else {
                return Ok(Node::Empty);
            };
            if fields.len() != 1 {
                return Err(self.syntax(start, raw_names));
            }
            if self.options.dialect >= 2
                && !(if numeric {
                    matches!(self.idx.schema.fields[field].kind, FieldKind::Numeric)
                } else {
                    matches!(self.idx.schema.fields[field].kind, FieldKind::Tag(_))
                })
            {
                return Err(field_error(
                    if numeric {
                        "Expected a NUMERIC field"
                    } else {
                        "Expected a TAG field"
                    },
                    start,
                    raw_names,
                ));
            }
            return if numeric {
                let mut words = raw
                    .split(u8::is_ascii_whitespace)
                    .filter(|word| !word.is_empty());
                let lo = bound(words.next().ok_or_else(|| self.syntax(raw_start, raw))?)?;
                let hi = bound(words.next().ok_or_else(|| self.syntax(raw_start, raw))?)?;
                if words.next().is_some() {
                    return Err(self.syntax(raw_start, raw));
                }
                Ok(Node::Numeric { field, lo, hi })
            } else {
                let terms = split(raw, b'|')
                    .map(|raw| term(raw.trim_ascii(), raw_start, self.options.dialect))
                    .collect::<io::Result<Vec<_>>>()?;
                Ok(Node::Tag { field, terms })
            };
        }
        if self.options.dialect >= 2
            && fields
                .iter()
                .any(|&i| !matches!(self.idx.schema.fields[i].kind, FieldKind::Text))
        {
            return Err(field_error("Expected a TEXT field", start, raw_names));
        }
        let grouped = matches!(self.q.get(self.at), Some(b'(' | b'"'));
        let node = if self.options.dialect == 1 && !grouped {
            self.and(depth + 1)?
        } else {
            self.item(depth + 1)?
        };
        Ok(if fields.is_empty() {
            Node::Empty
        } else {
            Node::Scope(fields, Box::new(node))
        })
    }
    fn phrase(&mut self) -> io::Result<Node<'q>> {
        let start = self.at;
        self.at += 1;
        let mut words = Vec::new();
        loop {
            self.space();
            if self.q.get(self.at) == Some(&b'"') {
                self.at += 1;
                break;
            }
            if self.at == self.q.len() {
                let (offset, near) = if self.options.dialect >= 2 {
                    (start, &b"\""[..])
                } else {
                    let at = self.q[..self.at]
                        .iter()
                        .rposition(u8::is_ascii_whitespace)
                        .map_or(start + 1, |p| p + 1);
                    (at, &self.q[at..self.at])
                };
                return Err(self.syntax(offset, near));
            }
            let at = self.at;
            let raw = self.word()?;
            if self.options.dialect == 1
                && !self.options.no_stopwords
                && self
                    .idx
                    .stopwords
                    .contains(&text::lowercase(&text::unescape(raw)))
            {
                return Err(self.syntax(at, raw));
            }
            words.push(Term {
                raw,
                kind: TermKind::Word,
            });
        }
        Ok(match words.len() {
            0 => Node::Empty,
            1 => Node::Exact(words.pop().unwrap()),
            _ => Node::Phrase(words),
        })
    }
    fn comparison(&mut self) -> io::Result<Option<Node<'q>>> {
        if self.q.get(self.at) != Some(&b'@') {
            return Ok(None);
        }
        let start = self.at;
        let mut end = start + 1;
        while self
            .q
            .get(end)
            .is_some_and(|c| !c.is_ascii_whitespace() && !b":()<>!=|{}[]".contains(c))
        {
            end += 1;
        }
        let name = &self.q[start + 1..end];
        let mut at = end;
        while self.q.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        let operator_start = at;
        if !self.q.get(at).is_some_and(|c| b"<>!=".contains(c)) {
            return Ok(None);
        }
        at += 1;
        if self.q.get(at) == Some(&b'=') {
            at += 1;
        }
        let operator = &self.q[operator_start..at];
        while self.q.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        let value_start = at;
        while self
            .q
            .get(at)
            .is_some_and(|c| !c.is_ascii_whitespace() && !b"|)(".contains(c))
        {
            at += 1;
        }
        let value = &self.q[value_start..at];
        if value.is_empty() {
            return Err(self.syntax(
                if value_start < self.q.len() {
                    value_start
                } else {
                    start
                },
                name,
            ));
        }
        if self.options.dialect == 1
            || !matches!(operator, b"<" | b"<=" | b">" | b">=" | b"==" | b"!=")
        {
            return Err(self.syntax(value_start, value));
        }
        let number = std::str::from_utf8(value)
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .filter(|n| !n.is_nan())
            .ok_or_else(|| self.syntax(value_start, value))?;
        let field = self
            .idx
            .schema
            .fields
            .iter()
            .position(|field| field.name == name)
            .ok_or_else(|| field_error("Unknown field", start, name))?;
        if !matches!(self.idx.schema.fields[field].kind, FieldKind::Numeric) {
            return Err(field_error("Expected a NUMERIC field", start, name));
        }
        let (lo, hi) = match operator {
            b"<" => ((f64::NEG_INFINITY, true), (number, false)),
            b"<=" => ((f64::NEG_INFINITY, true), (number, true)),
            b">" => ((number, false), (f64::INFINITY, true)),
            b">=" => ((number, true), (f64::INFINITY, true)),
            _ => ((number, true), (number, true)),
        };
        self.at = at;
        let node = Node::Numeric { field, lo, hi };
        Ok(Some(if operator == b"!=" {
            Node::Not(Box::new(node))
        } else {
            node
        }))
    }
}
fn bound(raw: &[u8]) -> io::Result<(f64, bool)> {
    let stripped = raw.strip_prefix(b"(").unwrap_or(raw);
    let raw_number = text::unescape(stripped);
    let value = std::str::from_utf8(&raw_number)
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|n| !n.is_nan())
        .ok_or_else(|| super::invalid("ERR invalid numeric range"))?;
    Ok((value, stripped.len() == raw.len()))
}
pub(super) fn split(raw: &[u8], separator: u8) -> impl Iterator<Item = &[u8]> {
    let mut escaped = false;
    raw.split(move |&byte| {
        let split = byte == separator && !escaped;
        escaped = !escaped && byte == b'\\';
        split
    })
}
fn term(raw: &[u8], offset: usize, dialect: u8) -> io::Result<Term<'_>> {
    if let Some(pattern) = raw
        .strip_prefix(b"w'")
        .and_then(|raw| raw.strip_suffix(b"'"))
    {
        return Ok(Term {
            raw: pattern,
            kind: if dialect >= 2 {
                TermKind::Glob
            } else {
                TermKind::Never
            },
        });
    }
    let fuzzy = raw.iter().take_while(|&&byte| byte == b'%').count();
    if fuzzy > 0 {
        if fuzzy > 3 {
            return Err(field_error("Syntax error", offset + 3, b""));
        }
        if raw.len() <= fuzzy * 2 || !raw.ends_with(&raw[..fuzzy]) {
            return Err(field_error("Syntax error", offset, raw));
        }
        return Ok(Term {
            raw: &raw[fuzzy..raw.len() - fuzzy],
            kind: TermKind::Fuzzy(fuzzy as u8),
        });
    }
    let leading = raw.first() == Some(&b'*');
    let trailing = raw.last() == Some(&b'*')
        && raw[..raw.len().saturating_sub(1)]
            .iter()
            .rev()
            .take_while(|&&c| c == b'\\')
            .count()
            % 2
            == 0;
    if leading || trailing {
        let start = usize::from(leading);
        let end = raw.len().saturating_sub(usize::from(trailing));
        return Ok(Term {
            raw: raw.get(start..end).unwrap_or_default(),
            kind: TermKind::Affix { leading, trailing },
        });
    }
    Ok(Term {
        raw,
        kind: TermKind::Word,
    })
}
