use super::{Attributes, Node, Term, TermKind, TermSource, field_error, lexer};
use crate::native::search::{FieldKind, QueryOptions, SearchIndex, text};
use std::io;

pub(super) fn parse<'q>(
    idx: &SearchIndex,
    q: &'q [u8],
    options: QueryOptions,
    parameters: Option<&crate::native::search::QueryParameters<'_>>,
) -> io::Result<Node<'q>> {
    if q.len() > 64 * 1024 {
        return Err(super::invalid("ERR search expression exceeds limit"));
    }
    let q = &q[..q.iter().position(|byte| *byte == 0).unwrap_or(q.len())];
    let mut parser = Parser {
        idx,
        q,
        at: 0,
        last: 0..0,
        operations: 0,
        options,
        parameters,
    };
    parser.gap();
    if parser.at == q.len() {
        return Ok(Node::Empty);
    }
    let root = parser.or(0)?;
    parser.gap();
    if parser.at != q.len() {
        return Err(parser.syntax(parser.at, &q[parser.at..parser.at + 1]));
    }
    fn validate_phonetic(
        node: &Node<'_>,
        idx: &SearchIndex,
        scope: Option<&[usize]>,
        phonetic: bool,
    ) -> io::Result<()> {
        match node {
            Node::Scope(fields, child) => {
                if phonetic
                    && fields
                        .iter()
                        .any(|field| !idx.schema.fields[*field].options.phonetic)
                {
                    return Err(super::invalid(
                        "SEARCH_QUERY_BAD field does not support phonetics",
                    ));
                }
                validate_phonetic(child, idx, Some(fields), phonetic)
            }
            Node::Attributes(attributes, child) => {
                fn term_node(node: &Node<'_>) -> bool {
                    match node {
                        Node::Term(_) | Node::Exact(_) => true,
                        Node::Scope(_, child) => term_node(child),
                        _ => false,
                    }
                }
                let explicit = attributes.phonetic.is_some() && term_node(child);
                if explicit
                    && scope.is_some_and(|fields| {
                        fields
                            .iter()
                            .any(|field| !idx.schema.fields[*field].options.phonetic)
                    })
                {
                    return Err(super::invalid(
                        "SEARCH_QUERY_BAD field does not support phonetics",
                    ));
                }
                validate_phonetic(child, idx, scope, phonetic || explicit)
            }
            Node::And(children) | Node::Or(children) => children
                .iter()
                .try_for_each(|node| validate_phonetic(node, idx, scope, phonetic)),
            Node::Not(child) | Node::Optional(child) => {
                validate_phonetic(child, idx, scope, phonetic)
            }
            _ => Ok(()),
        }
    }
    validate_phonetic(&root, idx, None, false)?;
    Ok(root)
}

struct Parser<'i, 'q, 'p, 'v> {
    idx: &'i SearchIndex,
    q: &'q [u8],
    at: usize,
    last: std::ops::Range<usize>,
    operations: usize,
    options: QueryOptions,
    parameters: Option<&'p crate::native::search::QueryParameters<'v>>,
}
impl<'q> Parser<'_, 'q, '_, '_> {
    fn syntax(&self, offset: usize, near: &[u8]) -> io::Error {
        field_error("Syntax error", offset, near)
    }
    fn space(&mut self) {
        while self.q.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }
    fn gap(&mut self) {
        self.at = lexer::skip(self.q, self.at, self.options.dialect);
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
            self.gap();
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
        self.gap();
        let first = self.item(depth)?;
        self.gap();
        if matches!(self.q.get(self.at), None | Some(b'|' | b')')) {
            return Ok(first);
        }
        let mut nodes = vec![first];
        while !matches!(self.q.get(self.at), None | Some(b'|' | b')')) {
            nodes.push(self.item(depth)?);
            self.gap();
        }
        nodes.retain(|node| !matches!(node, Node::Ignore));
        Ok(match nodes.len() {
            0 => Node::Ignore,
            1 => nodes.pop().unwrap(),
            _ => Node::And(nodes),
        })
    }
    fn item(&mut self, depth: usize) -> io::Result<Node<'q>> {
        let mut node = self.atom(depth)?;
        self.gap();
        while self.q.get(self.at..self.at + 2) == Some(b"=>") {
            self.at += 2;
            self.space();
            let attributes = self.attributes()?;
            node = match node {
                Node::Attributes(mut previous, child) => {
                    if attributes.weight.is_some() {
                        previous.weight = attributes.weight;
                    }
                    if attributes.slop.is_some() {
                        previous.slop = attributes.slop;
                    }
                    if attributes.in_order.is_some() {
                        previous.in_order = attributes.in_order;
                    }
                    if attributes.phonetic.is_some() {
                        previous.phonetic = attributes.phonetic;
                    }
                    Node::Attributes(previous, child)
                }
                node => Node::Attributes(attributes, Box::new(node)),
            };
            self.gap();
        }
        Ok(node)
    }
    fn attributes(&mut self) -> io::Result<Attributes> {
        if self.q.get(self.at) != Some(&b'{') {
            return Err(self.syntax(self.at, b""));
        }
        self.at += 1;
        let mut attributes = Attributes::default();
        loop {
            self.space();
            if self.q.get(self.at) == Some(&b'}') {
                self.at += 1;
                return Ok(attributes);
            }
            if self.q.get(self.at) != Some(&b'$') {
                return Err(self.syntax(self.at, b""));
            }
            self.at += 1;
            let start = self.at;
            while self
                .q
                .get(self.at)
                .is_some_and(|byte| byte.is_ascii_alphanumeric() || *byte == b'_')
            {
                self.at += 1;
            }
            let name = &self.q[start..self.at];
            self.space();
            if self.q.get(self.at) != Some(&b':') {
                return Err(self.syntax(self.at, name));
            }
            self.at += 1;
            self.space();
            let start = self.at;
            while self
                .q
                .get(self.at)
                .is_some_and(|byte| *byte != b';' && *byte != b'}' && !byte.is_ascii_whitespace())
            {
                if self.q[self.at] == b'\\' {
                    self.at += 1;
                }
                self.at = (self.at + 1).min(self.q.len());
            }
            let value = text::unescape(&self.q[start..self.at]);
            let invalid = || {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "SEARCH_SYNTAX Invalid value ({}) for `{}`",
                        String::from_utf8_lossy(&value),
                        String::from_utf8_lossy(name)
                    ),
                )
            };
            let boolean = || -> io::Result<bool> {
                if value.eq_ignore_ascii_case(b"true") || value == b"1".as_slice() {
                    Ok(true)
                } else if value.eq_ignore_ascii_case(b"false") || value == b"0".as_slice() {
                    Ok(false)
                } else {
                    Err(invalid())
                }
            };
            if name.eq_ignore_ascii_case(b"weight") {
                attributes.weight = Some(
                    std::str::from_utf8(&value)
                        .ok()
                        .and_then(|value| value.parse::<f64>().ok())
                        .filter(|value| value.partial_cmp(&0.) != Some(std::cmp::Ordering::Less))
                        .ok_or_else(invalid)?,
                );
            } else if name.eq_ignore_ascii_case(b"slop") {
                let value = std::str::from_utf8(&value)
                    .ok()
                    .and_then(|value| value.parse::<i64>().ok())
                    .filter(|value| *value >= -1)
                    .ok_or_else(invalid)?;
                attributes.slop = Some((value >= 0).then_some(value as usize));
            } else if name.eq_ignore_ascii_case(b"inorder") {
                attributes.in_order = Some(boolean()?);
            } else if name.eq_ignore_ascii_case(b"phonetic") {
                attributes.phonetic = Some(boolean()?);
            } else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "SEARCH_OPTION_INVALID Invalid attribute {}",
                        String::from_utf8_lossy(name)
                    ),
                ));
            }
            self.operations += 1;
            if self.operations > 4096 {
                return Err(super::invalid("ERR search expression exceeds limit"));
            }
            self.space();
            if self.q.get(self.at) == Some(&b';') {
                self.at += 1;
            } else if self.q.get(self.at) != Some(&b'}') {
                return Err(self.syntax(self.at, b""));
            }
        }
    }
    fn atom(&mut self, depth: usize) -> io::Result<Node<'q>> {
        self.gap();
        self.operations += 1;
        if depth > 64 || self.operations > 4096 {
            return Err(super::invalid("ERR search expression exceeds limit"));
        }
        match self.q.get(self.at) {
            Some(b'-' | b'~')
                if lexer::number_end(self.q, self.at, self.options.dialect) == self.at =>
            {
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
            Some(b'"' | b'\'')
                if self.options.dialect >= 2
                    && lexer::quoted_end(self.q, self.at)
                        .is_none_or(|end| self.q.get(end) != Some(&b'*')) =>
            {
                return self.exact();
            }
            Some(b'"') if self.options.dialect == 1 => return self.phrase(),
            None | Some(b'|' | b')') => return Err(self.syntax(self.at, b"")),
            _ => {}
        }
        if let Some(node) = self.comparison()? {
            return Ok(node);
        }
        if self
            .q
            .get(self.at..self.at + 9)
            .is_some_and(|word| word.eq_ignore_ascii_case(b"ismissing"))
        {
            let saved = self.at;
            self.at += 9;
            self.space();
            if self.q.get(self.at) == Some(&b'(') {
                return self.missing();
            }
            self.at = saved;
        }
        if self.q.get(self.at) == Some(&b'@') {
            return self.field(depth);
        }
        let start = self.at;
        let raw = self.word()?;
        let mut term = term(raw, start, self.options.dialect)?;
        if self.options.dialect >= 2
            && term.kind == TermKind::Word
            && lexer::number_end(self.q, start, self.options.dialect) == self.at
        {
            term.source = TermSource::Numeric;
        }
        if term.kind == TermKind::Word
            && !term.verbatim()
            && !self.options.no_stopwords
            && self.idx.stopwords.contains(&text::lowercase(&term.value()))
        {
            return Ok(Node::Ignore);
        }
        Ok(if raw == b"*" {
            Node::All
        } else {
            Node::Term(term)
        })
    }
    fn missing(&mut self) -> io::Result<Node<'q>> {
        self.at += 1;
        self.space();
        if self.q.get(self.at) != Some(&b'@') {
            let end = self.q[self.at..]
                .iter()
                .position(|byte| *byte == b')')
                .map_or(self.q.len(), |end| self.at + end);
            return Err(self.syntax(self.at, &self.q[self.at..end]));
        }
        self.at += 1;
        let start = self.at;
        while self
            .q
            .get(self.at)
            .is_some_and(|byte| *byte != b')' && !byte.is_ascii_whitespace())
        {
            if self.q[self.at] == b'\\' {
                self.at += 1;
            }
            self.at = (self.at + 1).min(self.q.len());
        }
        let raw = &self.q[start..self.at];
        self.space();
        if self.q.get(self.at) != Some(&b')') || raw.is_empty() || self.options.dialect == 1 {
            return Err(self.syntax(self.at, raw));
        }
        self.at += 1;
        let name = text::unescape(raw);
        let field = self
            .idx
            .schema
            .fields
            .iter()
            .position(|field| field.name == *name)
            .ok_or_else(|| field_error("Unknown field", start - 1, &name))?;
        if !self.idx.schema.fields[field].options.index_missing {
            return Err(field_error(
                "'ismissing' requires defining the field with 'INDEXMISSING'",
                start - 1,
                &name,
            ));
        }
        Ok(Node::Missing(field))
    }
    fn word(&mut self) -> io::Result<&'q [u8]> {
        let start = self.at;
        self.at = lexer::word_end(self.q, start, self.options.dialect);
        if start == self.at {
            let near = if matches!(self.q.get(start), Some(b'@' | b'$')) {
                &self.q[start + 1..lexer::term_end(self.q, start + 1)]
            } else {
                &self.q[self.last.clone()]
            };
            return Err(self.syntax(start, near));
        }
        self.last = start..self.at;
        Ok(&self.q[start..self.at])
    }
    fn field(&mut self, depth: usize) -> io::Result<Node<'q>> {
        let start = self.at;
        self.at += 1;
        let name_start = self.at;
        self.at = lexer::term_end(self.q, self.at);
        while self.q.get(self.at) == Some(&b'|') {
            self.at += 1;
            self.at = lexer::term_end(self.q, self.at);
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
        self.last = name_start..self.at;
        self.gap();
        if self.q.get(self.at) != Some(&b':') {
            let end = lexer::word_end(self.q, self.at, self.options.dialect);
            if end > self.at {
                return Err(self.syntax(self.at, &self.q[self.at..end]));
            }
            return Err(self.syntax(start, raw_names));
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
            if tag
                && (raw.trim_ascii().is_empty()
                    || self.options.dialect == 1 && raw.trim_ascii() == b"\"\"")
            {
                return Err(self.syntax(raw_start, raw_names));
            }
            let Some(&field) = fields.first() else {
                return Ok(Node::Empty);
            };
            if fields.len() != 1 {
                return Err(self.syntax(start, raw_names));
            }
            if numeric {
                let words: Vec<_> = whitespace_words(raw)
                    .filter(|word| !word.is_empty())
                    .collect();
                let predicate_word = words.first().copied().unwrap_or_default();
                let geometry = !predicate_word.is_empty()
                    && predicate_word.iter().all(u8::is_ascii_alphabetic)
                    && !predicate_word.eq_ignore_ascii_case(b"inf")
                    && !predicate_word.eq_ignore_ascii_case(b"nan");
                if geometry {
                    let Some(parameter) = words.get(1).filter(|word| word.starts_with(b"$")) else {
                        let Some(near) = words.get(1).copied() else {
                            return Err(self.syntax(raw_start + raw.len(), predicate_word));
                        };
                        let offset = near.as_ptr().addr() - self.q.as_ptr().addr();
                        let remaining = &self.q[offset..raw_start + raw.len()];
                        let near = if matches!(remaining.first(), Some(b'\"' | b'\'')) {
                            let end = remaining[1..]
                                .iter()
                                .position(|byte| *byte == remaining[0])
                                .map_or(remaining.len(), |i| i + 1);
                            &remaining[1..end]
                        } else {
                            let mut end = 0;
                            while end < remaining.len() {
                                if remaining[end] == b'\\' {
                                    end = (end + 2).min(remaining.len());
                                } else if remaining[end].is_ascii_whitespace()
                                    || b"(){}[]".contains(&remaining[end])
                                {
                                    break;
                                } else {
                                    end += 1;
                                }
                            }
                            &remaining[..end]
                        };
                        return Err(self.syntax(offset, near));
                    };
                    if words.len() != 2 {
                        return Err(field_error(
                            "Syntax error: expecting vector similarity range command",
                            predicate_word.as_ptr().addr() - self.q.as_ptr().addr(),
                            predicate_word,
                        ));
                    }
                    let predicate = crate::native::search::geometry::Predicate::parse(predicate_word)
                        .ok_or_else(|| super::invalid(format!(
                            "SEARCH_SYNTAX Syntax error: Expecting a geoshape predicate at offset {}",
                            parameter.as_ptr().addr() - self.q.as_ptr().addr()
                        )))?;
                    let FieldKind::GeoShape(coordinates) = self.idx.schema.fields[field].kind
                    else {
                        return Err(field_error("Expected a GEOSHAPE field", start, raw_names));
                    };
                    let name = &parameter[1..];
                    let wkt = self
                        .parameters
                        .and_then(|parameters| parameters.get(name))
                        .ok_or_else(|| {
                            super::invalid(format!(
                                "SEARCH_PARAM_MISSING No such parameter `{}`",
                                String::from_utf8_lossy(name)
                            ))
                        })?;
                    let shape = crate::native::search::geometry::Shape::parse(wkt, coordinates)
                        .map_err(|message| {
                            super::invalid(format!(
                                "SEARCH_VALUE_BAD Error querying geoshape index: {message}"
                            ))
                        })?;
                    return Ok(Node::GeoShape {
                        field,
                        predicate,
                        wkt: wkt.to_vec(),
                        shape,
                    });
                }
            }
            let geo = numeric
                && whitespace_words(raw)
                    .filter(|word| !word.is_empty())
                    .count()
                    == 4;
            if self.options.dialect >= 2
                && !(if numeric {
                    if geo {
                        matches!(self.idx.schema.fields[field].kind, FieldKind::Geo)
                    } else {
                        matches!(self.idx.schema.fields[field].kind, FieldKind::Numeric)
                    }
                } else {
                    matches!(self.idx.schema.fields[field].kind, FieldKind::Tag(_))
                })
            {
                return Err(field_error(
                    if geo {
                        "Expected a GEO field"
                    } else if numeric {
                        "Expected a NUMERIC field"
                    } else {
                        "Expected a TAG field"
                    },
                    start,
                    raw_names,
                ));
            }
            if geo {
                let words: Vec<_> = whitespace_words(raw)
                    .filter(|word| !word.is_empty())
                    .collect();
                let number = |raw: &[u8]| {
                    std::str::from_utf8(&text::unescape(raw))
                        .ok()
                        .and_then(|value| value.parse::<f64>().ok())
                };
                let invalid_coordinate = |word: &[u8]| {
                    if self.options.dialect >= 2 {
                        self.syntax(words[2].as_ptr().addr() - self.q.as_ptr().addr(), words[2])
                    } else {
                        self.syntax(word.as_ptr().addr() - self.q.as_ptr().addr(), word)
                    }
                };
                let longitude = number(words[0]).ok_or_else(|| invalid_coordinate(words[0]))?;
                let latitude = number(words[1]).ok_or_else(|| invalid_coordinate(words[1]))?;
                if !(-180. ..=180.).contains(&longitude) || !(-90. ..=90.).contains(&latitude) {
                    return Err(super::invalid("SEARCH_SYNTAX Invalid GeoFilter lat/lon"));
                }
                let radius = number(words[2])
                    .filter(|radius| *radius > 0.)
                    .ok_or_else(|| super::invalid("SEARCH_SYNTAX Invalid GeoFilter radius"))?;
                let unit = if words[3].eq_ignore_ascii_case(b"m") {
                    "m"
                } else if words[3].eq_ignore_ascii_case(b"km") {
                    "km"
                } else if words[3].eq_ignore_ascii_case(b"ft") {
                    "ft"
                } else if words[3].eq_ignore_ascii_case(b"mi") {
                    "mi"
                } else {
                    return Err(super::invalid("SEARCH_SYNTAX Invalid GeoFilter unit"));
                };
                return Ok(
                    if matches!(self.idx.schema.fields[field].kind, FieldKind::Geo) {
                        Node::Geo {
                            field,
                            center: crate::native::GeoPoint {
                                longitude,
                                latitude,
                            },
                            radius,
                            unit,
                        }
                    } else {
                        Node::Empty
                    },
                );
            }
            if numeric && !matches!(self.idx.schema.fields[field].kind, FieldKind::Numeric) {
                return Ok(Node::Empty);
            }
            return if numeric {
                let mut words = whitespace_words(raw).filter(|word| !word.is_empty());
                let lo = bound(words.next().ok_or_else(|| self.syntax(raw_start, raw))?)?;
                let hi = bound(words.next().ok_or_else(|| self.syntax(raw_start, raw))?)?;
                if words.next().is_some() {
                    return Err(self.syntax(raw_start, raw));
                }
                Ok(Node::Numeric { field, lo, hi })
            } else {
                let terms = split(raw, b'|')
                    .map(|raw| {
                        let raw = raw.trim_ascii();
                        let mut term = term(
                            if raw == b"\"\"" { b"" } else { raw },
                            raw_start,
                            self.options.dialect,
                        )?;
                        term.source = TermSource::Tag;
                        Ok(term)
                    })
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
        if matches!(self.q.get(self.at..self.at + 2), Some(b"\"\"" | b"''")) {
            if self.options.dialect == 1 {
                return Err(self.syntax(self.at + 1, raw_names));
            }
            if fields
                .iter()
                .any(|&field| !self.idx.schema.fields[field].options.index_empty)
            {
                return Err(super::invalid(
                    "SEARCH_SYNTAX Use `INDEXEMPTY` in field creation in order to index and query for empty strings",
                ));
            }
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
            self.gap();
            if self.q.get(self.at) == Some(&b'"') {
                self.at += 1;
                break;
            }
            if self.at == self.q.len() {
                let (offset, near) = words.last().map_or((start, &b""[..]), |term: &Term<'_>| {
                    (term.raw.as_ptr().addr() - self.q.as_ptr().addr(), term.raw)
                });
                return Err(self.syntax(offset, near));
            }
            let at = self.at;
            let raw = self.word()?;
            if self.options.dialect == 1
                && !self.options.no_stopwords
                && self
                    .idx
                    .stopwords
                    .contains(&text::lowercase(&lexer::unescape(raw)))
            {
                return Err(self.syntax(at, raw));
            }
            let term = term(raw, at, self.options.dialect)?;
            if term.kind != TermKind::Word {
                return Err(self.syntax(at, term.raw));
            }
            words.push(term);
        }
        Ok(match words.len() {
            0 if self.options.dialect >= 2 => Node::EmptyText,
            0 => return Err(self.syntax(self.at - 1, &self.q[self.last.clone()])),
            1 => Node::Exact(words.pop().unwrap()),
            _ => Node::Phrase(words),
        })
    }
    fn exact(&mut self) -> io::Result<Node<'q>> {
        let start = self.at;
        let end = lexer::quoted_end(self.q, start)
            .ok_or_else(|| self.syntax(start, &self.q[start..start + 1]))?;
        self.at = end;
        let raw = &self.q[start + 1..end - 1];
        if raw.is_empty() {
            return Ok(Node::EmptyText);
        }
        let mut words: Vec<_> = lexer::exact_words(raw)
            .map(|raw| Term {
                raw,
                kind: TermKind::Word,
                source: TermSource::Query,
            })
            .collect();
        if let Some(term) = words.last() {
            let at = term.raw.as_ptr().addr() - self.q.as_ptr().addr();
            self.last = at..at + term.raw.len();
        }
        Ok(match words.len() {
            0 => Node::Phrase(words),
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
    if let Some(pattern) = raw.strip_prefix(b"w").and_then(unquote) {
        return Ok(Term {
            raw: pattern,
            kind: if dialect >= 2 {
                TermKind::Glob
            } else {
                TermKind::Never
            },
            source: TermSource::Query,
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
            source: TermSource::Query,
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
        let raw = raw.get(start..end).unwrap_or_default();
        return Ok(Term {
            raw: if dialect >= 2 {
                unquote(raw).unwrap_or(raw)
            } else {
                raw
            },
            kind: TermKind::Affix { leading, trailing },
            source: TermSource::Query,
        });
    }
    Ok(Term {
        raw,
        kind: TermKind::Word,
        source: TermSource::Query,
    })
}

fn unquote(raw: &[u8]) -> Option<&[u8]> {
    (raw.len() >= 2 && matches!(raw.first(), Some(b'\'' | b'"')) && raw.first() == raw.last())
        .then(|| &raw[1..raw.len() - 1])
}

fn whitespace_words(raw: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut at = 0;
    std::iter::from_fn(move || {
        while raw.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        let start = at;
        while let Some(&byte) = raw.get(at) {
            if byte == b'\\' {
                at = (at + 2).min(raw.len());
            } else if byte.is_ascii_whitespace() {
                break;
            } else {
                at += 1;
            }
        }
        (start != at).then_some(&raw[start..at])
    })
}
