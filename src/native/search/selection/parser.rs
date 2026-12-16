use super::{
    Attributes, Node, TagTerm, Term, TermKind, TermSource, field_error, lexer, parameters,
};
use crate::native::search::{FieldKind, QueryOptions, SearchIndex, text};
use parameters::Number;
use std::io;

pub(super) fn parse<'q>(
    idx: &SearchIndex,
    q: &'q [u8],
    options: QueryOptions,
    parameters: Option<&crate::native::search::QueryParameters<'q>>,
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
        binding_error: None,
        parameter_terms: false,
        text_scope: false,
    };
    parser.gap();
    if parser.at == q.len() {
        return Ok(Node::Empty);
    }
    // In dialect 1 the bare wildcard is a complete query, never a
    // subexpression. Keep ordinary affix terms such as *foo unchanged.
    if options.dialect == 1
        && q[parser.at] == b'*'
        && lexer::word_end(q, parser.at, 1) == parser.at + 1
    {
        parser.at += 1;
        parser.gap();
        if parser.at != q.len() {
            return Err(parser.unexpected(parser.at, b""));
        }
        return Ok(Node::All);
    }
    let root = parser.or(0)?;
    parser.gap();
    if parser.at != q.len() {
        return Err(parser.syntax(parser.at, &q[parser.last.clone()]));
    }
    if let Some(error) = parser.binding_error {
        return Err(error);
    }
    if parser.parameter_terms {
        fn empty_terms(
            index: &SearchIndex,
            node: &Node<'_>,
            scope: Option<&[usize]>,
        ) -> io::Result<()> {
            let supported = |fields: Option<&[usize]>| {
                index.schema.fields.iter().enumerate().any(|(i, field)| {
                    fields.is_none_or(|fields| fields.contains(&i))
                        && matches!(field.kind, FieldKind::Text)
                        && field.options.index_empty
                })
            };
            let missing = match node {
                Node::Term(term) => {
                    term.kind == TermKind::Word && term.raw.is_empty() && !supported(scope)
                }
                Node::Tag { field, terms } => {
                    !index.schema.fields[*field].options.index_empty
                        && terms.iter().any(|term| {
                            let term = term.term();
                            term.kind == TermKind::Word && term.raw.is_empty()
                        })
                }
                Node::Scope(fields, child) => return empty_terms(index, child, Some(fields)),
                Node::And(children) | Node::Or(children) => {
                    return children
                        .iter()
                        .try_for_each(|node| empty_terms(index, node, scope));
                }
                Node::Not(child) | Node::Optional(child) | Node::Attributes(_, child) => {
                    return empty_terms(index, child, scope);
                }
                _ => false,
            };
            if missing {
                Err(super::invalid(
                    "SEARCH_SYNTAX Use `INDEXEMPTY` in field creation in order to index and query for empty strings",
                ))
            } else {
                Ok(())
            }
        }
        empty_terms(idx, &root, None)?;
    }
    Ok(root)
}

// Validate the fully bound tree, including legacy FILTER predicates. Syntax
// and binding failures take precedence over range validation.
pub(super) fn validate(idx: &SearchIndex, root: &Node<'_>) -> io::Result<()> {
    fn visit(
        node: &Node<'_>,
        idx: &SearchIndex,
        scope: Option<&[usize]>,
        phonetic: bool,
    ) -> io::Result<()> {
        match node {
            // Redis 8.12 checks reversed bounds only on schemas with a
            // TEXT or TAG field lacking INDEXEMPTY. Otherwise a reversed
            // range is valid and has no matches. Inspect the schema only
            // for reversed bounds so ordinary queries need no extra scan.
            Node::Numeric { field, lo, hi }
                if lo.0 > hi.0
                    && idx.schema.fields.iter().any(|f| {
                        matches!(f.kind, FieldKind::Text | FieldKind::Tag(_))
                            && !f.options.index_empty
                    }) =>
            {
                Err(super::invalid(format!(
                    "SEARCH_SYNTAX Invalid numeric range (min > max): @{}:[{:.6} {:.6}]",
                    String::from_utf8_lossy(&idx.schema.fields[*field].name),
                    lo.0,
                    hi.0
                )))
            }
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
                visit(child, idx, Some(fields), phonetic)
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
                visit(child, idx, scope, phonetic || explicit)
            }
            Node::And(children) | Node::Or(children) => children
                .iter()
                .try_for_each(|node| visit(node, idx, scope, phonetic)),
            Node::Not(child) | Node::Optional(child) => visit(child, idx, scope, phonetic),
            _ => Ok(()),
        }
    }
    visit(root, idx, None, false)
}

struct Parser<'i, 'q, 'p> {
    idx: &'i SearchIndex,
    q: &'q [u8],
    at: usize,
    last: std::ops::Range<usize>,
    operations: usize,
    options: QueryOptions,
    parameters: Option<&'p crate::native::search::QueryParameters<'q>>,
    binding_error: Option<io::Error>,
    parameter_terms: bool,
    text_scope: bool,
}
impl<'q> Parser<'_, 'q, '_> {
    // Binding cannot change source grammar. Keep its first failure until all
    // source tokens have been validated; attributes deliberately bind eagerly.
    fn bind<T>(&mut self, result: io::Result<T>) -> Option<T> {
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                self.binding_error.get_or_insert(error);
                None
            }
        }
    }
    fn bind_term(&mut self, term: Term<'q>, tag: bool) -> Option<Term<'q>> {
        if matches!(term.source, TermSource::Parameter) {
            self.parameter_terms = true;
            self.bind(parameters::term(term, self.parameters, tag))
        } else {
            Some(term)
        }
    }
    fn syntax(&self, offset: usize, near: &[u8]) -> io::Error {
        field_error("Syntax error", offset, near)
    }
    // Syntax errors preserve the previous word for punctuation and use
    // the unadorned token (without $, @, quotes or affixes) otherwise.
    fn unexpected(&self, at: usize, previous: &[u8]) -> io::Error {
        let dialect = self.options.dialect;
        if dialect >= 2
            && let Some(end) = lexer::quoted_end(self.q, at)
        {
            return self.syntax(at, &self.q[at + 1..end - 1]);
        }
        if self.q.get(at..at + 2) == Some(b"=>") {
            return self.syntax(at, &self.q[at + 1..(at + 3).min(self.q.len())]);
        }
        let start = at + usize::from(matches!(self.q.get(at), Some(b'@' | b'$' | b'*')));
        let end = lexer::term_end(self.q, start).max(lexer::number_end(self.q, start, dialect));
        self.syntax(
            at,
            if end > start {
                &self.q[start..end]
            } else {
                previous
            },
        )
    }
    fn space(&mut self) {
        while self.q.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }
    fn gap(&mut self) {
        self.at = lexer::skip(self.q, self.at, self.options.dialect);
    }
    // Dialect 1 groups adjacent plain terms before applying a modifier. A
    // following modifier or unary operator can end that scope, while an OR
    // extends it. Keep these binding rules separate from dialect 2 text_expr.
    fn legacy(&mut self, depth: usize, minimum: u8) -> io::Result<Node<'q>> {
        let mut node = self.item(depth)?;
        loop {
            self.gap();
            let priority = match self.q.get(self.at) {
                None | Some(b')') => 0,
                Some(b'|') => 28,
                Some(b'@') => 26,
                Some(b'(') => 23,
                Some(b'"') => 12,
                Some(b'~') => 10,
                Some(b'%') => 21,
                Some(b'-') if lexer::number_end(self.q, self.at, 1) == self.at => 14,
                _ => {
                    let end = lexer::word_end(self.q, self.at, 1);
                    if end == self.at {
                        1
                    } else {
                        let value = term(&self.q[self.at..end], self.at, 1)?;
                        match value.kind {
                            TermKind::Affix { .. } => 20,
                            _ if !self.options.no_stopwords
                                && self
                                    .idx
                                    .stopwords
                                    .contains(&text::lowercase(&value.value())) =>
                            {
                                16
                            }
                            _ if lexer::number_end(self.q, self.at, 1) == end => 15,
                            _ => 19,
                        }
                    }
                }
            };
            if priority <= minimum {
                return Ok(node);
            }
            let union = self.q.get(self.at) == Some(&b'|');
            if union {
                let separator = self.at;
                self.at += 1;
                self.gap();
                if self.at == self.q.len() {
                    return Err(self.syntax(separator, &self.q[self.last.clone()]));
                }
            }
            let right = self.legacy(depth + 1, if union { 28 } else { 27 })?;
            node = match (node, right) {
                (Node::Ignore, other) | (other, Node::Ignore) => other,
                (Node::Or(mut children), right) if union => {
                    children.push(right);
                    Node::Or(children)
                }
                (Node::And(mut children), right) if !union => {
                    children.push(right);
                    Node::And(children)
                }
                (left, right) if union => Node::Or(vec![left, right]),
                (left, right) => Node::And(vec![left, right]),
            };
        }
    }
    fn or(&mut self, depth: usize) -> io::Result<Node<'q>> {
        if self.options.dialect == 1 {
            return self.legacy(depth, 0);
        }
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
                return Err(self.syntax(separator, &self.q[self.last.clone()]));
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
            let arrow = self.at;
            self.at += 2;
            self.space();
            if self.options.dialect == 1 && self.q.get(self.at) != Some(&b'{') {
                self.gap();
                let near = &self.q[arrow + 1..(arrow + 3).min(self.q.len())];
                return Err(if self.at == self.q.len() {
                    self.syntax(arrow, near)
                } else {
                    self.unexpected(self.at, near)
                });
            }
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
            let dialect = self.options.dialect;
            self.at = lexer::word_end(self.q, start, dialect);
            if dialect == 1 && self.at == start {
                return Err(self.unexpected(start, name));
            }
            let next = lexer::skip(self.q, self.at, dialect);
            if !matches!(self.q.get(next), Some(b';' | b'}')) {
                let value = &self.q[start..self.at];
                return Err(self.unexpected(next, value.strip_prefix(b"$").unwrap_or(value)));
            }
            let raw_value = &self.q[start..self.at];
            let value = if self.options.dialect >= 2
                && let Some(parameter) = raw_value.strip_prefix(b"$")
            {
                std::borrow::Cow::Borrowed(parameters::string(parameters::get(
                    self.parameters,
                    parameter,
                )?))
            } else {
                text::unescape(unquote(raw_value).unwrap_or(raw_value))
            };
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
                let child = Box::new(if self.options.dialect == 1 {
                    self.legacy(depth + 1, if optional { 10 } else { 14 })?
                } else {
                    self.item(depth + 1)?
                });
                return Ok(if optional {
                    Node::Optional(child)
                } else {
                    Node::Not(child)
                });
            }
            Some(b'(') => {
                let open = self.at;
                self.at += 1;
                self.gap();
                if self.at == self.q.len() {
                    return Err(self.syntax(open, &self.q[self.last.clone()]));
                }
                let child = self.or(depth + 1)?;
                if self.q.get(self.at) != Some(&b')') {
                    // At EOF the diagnostic points at the final token. Closing
                    // punctuation moves the offset but preserves the last word.
                    let end = self.q[..self.at].trim_ascii_end().len();
                    let offset = if end > self.last.end {
                        end - 1
                    } else {
                        self.last.start
                    };
                    return Err(self.syntax(offset, &self.q[self.last.clone()]));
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
        if self.text_scope && self.options.dialect >= 2 && self.q.get(self.at) == Some(&b'@') {
            let end = lexer::term_end(self.q, self.at + 1);
            return Err(self.syntax(self.at, &text::unescape(&self.q[self.at + 1..end])));
        }
        if (self.text_scope || self.options.dialect == 1)
            && self.q.get(self.at) == Some(&b'*')
            && lexer::word_end(self.q, self.at, self.options.dialect) == self.at + 1
        {
            return Err(self.syntax(self.at, &self.q[self.last.clone()]));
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
            && !matches!(term.source, TermSource::Parameter)
            && !self.options.no_stopwords
            && self.idx.stopwords.contains(&text::lowercase(&term.value()))
        {
            return Ok(Node::Ignore);
        }
        if matches!(term.source, TermSource::Parameter) {
            let at = term.raw.as_ptr().addr() - self.q.as_ptr().addr();
            self.last = at..at + term.raw.len();
        }
        Ok(if raw == b"*" {
            Node::All
        } else if let Some(term) = self.bind_term(term, false) {
            if self.options.dialect == 1 && term.kind == TermKind::Word {
                self.legacy_terms(term)?
            } else {
                Node::Term(term)
            }
        } else {
            Node::Empty
        })
    }
    fn legacy_terms(&mut self, first: Term<'q>) -> io::Result<Node<'q>> {
        let mut children = vec![Node::Term(first)];
        loop {
            self.gap();
            let end = lexer::word_end(self.q, self.at, 1);
            if end == self.at || &self.q[self.at..end] == b"*" || self.q[self.at] == b'%' {
                break;
            }
            let value = term(&self.q[self.at..end], self.at, 1)?;
            if value.kind != TermKind::Word {
                break;
            }
            let stopword = !self.options.no_stopwords
                && self
                    .idx
                    .stopwords
                    .contains(&text::lowercase(&value.value()));
            // A stopword can extend an existing term list, but cannot form
            // the second term that introduces one.
            if stopword && children.len() == 1 {
                break;
            }
            self.operations += 1;
            if self.operations > 4096 {
                return Err(super::invalid("ERR search expression exceeds limit"));
            }
            self.last = self.at..end;
            self.at = end;
            if !stopword {
                children.push(Node::Term(value));
            }
        }
        Ok(if children.len() == 1 {
            children.pop().unwrap()
        } else {
            Node::And(children)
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
        if self.options.dialect == 1
            && self.q[start..self.at].starts_with(b"%")
            && self.q[start..self.at].iter().all(|&byte| byte == b'%')
        {
            let next = lexer::skip(self.q, self.at, 1);
            return Err(if next == self.q.len() {
                self.syntax(self.at - 1, &self.q[self.last.clone()])
            } else {
                self.unexpected(next, &self.q[self.last.clone()])
            });
        }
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
        let names = split(raw_names, b'|').collect::<Vec<_>>();
        for (position, raw) in names.iter().copied().enumerate() {
            let name = text::unescape(raw);
            let offset = if position == 0 {
                start
            } else {
                raw.as_ptr().addr() - self.q.as_ptr().addr()
            };
            if let Some(i) = self
                .idx
                .schema
                .fields
                .iter()
                .position(|field| field.name == *name)
            {
                if self.options.dialect >= 2
                    && names.len() > 1
                    && !matches!(self.idx.schema.fields[i].kind, FieldKind::Text)
                {
                    return Err(field_error("Expected a TEXT field", offset, &name));
                }
                fields.push(i);
            } else if self.options.dialect >= 2 {
                return Err(field_error("Unknown field", offset, &name));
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
        if self.options.dialect == 1 && lexer::skip(self.q, self.at, 1) == self.q.len() {
            return Err(self.syntax(self.at - 1, raw_names));
        }
        let numeric = self.q.get(self.at) == Some(&b'[');
        let tag = self.q.get(self.at) == Some(&b'{');
        if numeric || tag {
            let end = if numeric { b']' } else { b'}' };
            let raw_start = self.at + 1;
            self.at += 1;
            while self.q.get(self.at).is_some_and(|&byte| byte != end) {
                if tag
                    && self.options.dialect == 1
                    && self.q[self.at] == b'$'
                    && lexer::term_end(self.q, self.at + 1) > self.at + 1
                {
                    return Err(self.unexpected(self.at, raw_names));
                }
                if tag
                    && self.options.dialect >= 2
                    && let Some(close) = lexer::quoted_end(self.q, self.at)
                {
                    self.at = close;
                    continue;
                }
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
            let words = if !numeric {
                Vec::new()
            } else if self.options.dialect == 1 {
                self.legacy_bracket(raw_start, raw_names)?
            } else {
                bracket_words(raw, self.options.dialect)
            };
            let Some(&field) = fields.first() else {
                return Ok(Node::Empty);
            };
            if fields.len() != 1 {
                return Err(self.syntax(start, raw_names));
            }
            if numeric {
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
                        if words.len() == 2 && Number::parse(near, self.options.dialect).is_some() {
                            // TERM + numeric can still start a vector-range
                            // clause. Its missing blob is discovered by the
                            // closing bracket, which retains the numeric token
                            // as the diagnostic's nearest value.
                            return Err(self.syntax(raw_start + raw.len(), near));
                        }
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
                    let bound = (|| {
                        let wkt =
                            parameters::string(parameters::get(self.parameters, &parameter[1..])?);
                        let shape = crate::native::search::geometry::Shape::parse(wkt, coordinates)
                            .map_err(|message| {
                                super::invalid(format!(
                                    "SEARCH_VALUE_BAD Error querying geoshape index: {message}"
                                ))
                            })?;
                        Ok(Node::GeoShape {
                            field,
                            predicate,
                            wkt: wkt.to_vec(),
                            shape,
                        })
                    })();
                    return Ok(self.bind(bound).unwrap_or(Node::Empty));
                }
            }
            let geo = numeric && words.len() == 4;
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
                let mut coordinates = Vec::with_capacity(3);
                for (i, raw) in words[..3].iter().enumerate() {
                    coordinates.push(Number::parse(raw, self.options.dialect).ok_or_else(
                        || {
                            let near = if self.options.dialect >= 2 && i == 0 {
                                words[2]
                            } else {
                                raw
                            };
                            self.syntax(near.as_ptr().addr() - self.q.as_ptr().addr(), near)
                        },
                    )?);
                }
                let bound = (|| {
                    let longitude = coordinates[0].resolve(self.parameters)?;
                    let latitude = coordinates[1].resolve(self.parameters)?;
                    let radius = coordinates[2].resolve(self.parameters)?;
                    if longitude < -180. || longitude > 180. || latitude < -90. || latitude > 90. {
                        return Err(super::invalid("SEARCH_SYNTAX Invalid GeoFilter lat/lon"));
                    }
                    if radius <= 0. {
                        return Err(super::invalid("SEARCH_SYNTAX Invalid GeoFilter radius"));
                    }
                    let unit = if let Some(name) = words[3].strip_prefix(b"$") {
                        parameters::string(parameters::get(self.parameters, name)?)
                    } else {
                        words[3]
                    };
                    let unit = if unit.eq_ignore_ascii_case(b"m") {
                        "m"
                    } else if unit.eq_ignore_ascii_case(b"km") {
                        "km"
                    } else if unit.eq_ignore_ascii_case(b"ft") {
                        "ft"
                    } else if unit.eq_ignore_ascii_case(b"mi") {
                        "mi"
                    } else {
                        return Err(super::invalid("SEARCH_SYNTAX Invalid GeoFilter unit"));
                    };
                    Ok(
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
                    )
                })();
                return Ok(self.bind(bound).unwrap_or(Node::Empty));
            }
            if numeric && !matches!(self.idx.schema.fields[field].kind, FieldKind::Numeric) {
                return Ok(Node::Empty);
            }
            return if numeric {
                if words.len() != 2 {
                    return Err(self.syntax(raw_start, raw));
                }
                let parse = |raw: &'q [u8]| {
                    let stripped = raw.strip_prefix(b"(").unwrap_or(raw);
                    Number::parse(stripped, self.options.dialect)
                        .map(|number| (number, stripped.len() == raw.len()))
                        .ok_or_else(|| {
                            self.syntax(raw.as_ptr().addr() - self.q.as_ptr().addr(), raw)
                        })
                };
                let (lo, include_lo) = parse(words[0])?;
                let (hi, include_hi) = parse(words[1])?;
                let last = match hi {
                    Number::Parameter { name, .. } => name,
                    Number::Literal(_) => words[1]
                        .strip_prefix(b"(")
                        .unwrap_or(words[1])
                        .trim_ascii_start(),
                };
                let offset = last.as_ptr().addr() - self.q.as_ptr().addr();
                self.last = offset..offset + last.len();
                let bound = (|| {
                    Ok(Node::Numeric {
                        field,
                        lo: (lo.range(self.parameters, true)?, include_lo),
                        hi: (hi.range(self.parameters, false)?, include_hi),
                    })
                })();
                Ok(self.bind(bound).unwrap_or(Node::Empty))
            } else {
                let terms = self.tag_terms(raw, raw_start)?;
                Ok(Node::Tag { field, terms })
            };
        }
        let wrong_type = fields
            .iter()
            .any(|&i| !matches!(self.idx.schema.fields[i].kind, FieldKind::Text));
        if matches!(self.q.get(self.at..self.at + 2), Some(b"\"\"" | b"''")) {
            if self.options.dialect == 1 {
                return Err(self.syntax(self.at + 1, raw_names));
            }
            if !wrong_type
                && fields
                    .iter()
                    .any(|&field| !self.idx.schema.fields[field].options.index_empty)
            {
                return Err(super::invalid(
                    "SEARCH_SYNTAX Use `INDEXEMPTY` in field creation in order to index and query for empty strings",
                ));
            }
        }
        let previous = self.text_scope;
        self.text_scope = true;
        let parsed = if self.options.dialect == 1 {
            self.legacy(depth + 1, 26)
        } else {
            self.item(depth + 1)
        };
        self.text_scope = previous;
        let node = parsed?;
        if self.options.dialect >= 2 && wrong_type {
            return Err(field_error(
                "Expected a TEXT field",
                start,
                &text::unescape(raw_names),
            ));
        }
        fields.retain(|&field| matches!(self.idx.schema.fields[field].kind, FieldKind::Text));
        fields.sort_unstable();
        fields.dedup();
        // An empty mask restricts text leaves, not Boolean operators. In
        // particular, NOT/OPTIONAL over such a leaf still matches documents.
        Ok(if matches!(node, Node::Ignore) {
            node
        } else {
            Node::Scope(fields, Box::new(node))
        })
    }
    fn tag_terms(&mut self, raw: &'q [u8], offset: usize) -> io::Result<Vec<TagTerm<'q>>> {
        if self.options.dialect == 1 {
            return split(raw, b'|')
                .map(|raw| {
                    let raw = raw.trim_ascii();
                    let mut term = term(if raw == b"\"\"" { b"" } else { raw }, offset, 1)?;
                    term.source = TermSource::Tag;
                    Ok(TagTerm::Single(term))
                })
                .collect();
        }
        let mut groups = Vec::new();
        let mut parts: Vec<Term<'q>> = Vec::new();
        let mut at = 0;
        let mut last = raw;
        loop {
            at = lexer::skip(raw, at, self.options.dialect);
            if at == raw.len() || raw.get(at) == Some(&b'|') {
                if parts.is_empty() {
                    return Err(self.syntax(offset + at, last));
                }
                groups.push(std::mem::take(&mut parts));
                if at == raw.len() {
                    break;
                }
                at += 1;
                continue;
            }
            let end = lexer::word_end(raw, at, self.options.dialect);
            if end == at {
                return Err(self.syntax(offset + at, last));
            }
            let token = &raw[at..end];
            let parsed = if let Some(quoted) = unquote(token) {
                Term {
                    raw: quoted,
                    kind: TermKind::Word,
                    source: TermSource::Query,
                }
            } else {
                term(token, offset + at, self.options.dialect)?
            };
            if matches!(parsed.kind, TermKind::Fuzzy(_) | TermKind::Never)
                || !parts.is_empty()
                    && (parsed.kind != TermKind::Word || parts[0].kind != TermKind::Word)
            {
                return Err(self.syntax(offset + at, parsed.raw));
            }
            last = parsed.raw;
            parts.push(parsed);
            at = end;
        }
        let mut terms = Vec::with_capacity(groups.len());
        for parts in groups {
            let bound: Option<Vec<_>> = parts
                .into_iter()
                .map(|term| self.bind_term(term, true))
                .collect();
            let Some(mut parts) = bound else {
                continue;
            };
            if parts.len() == 1 {
                terms.push(TagTerm::Single(parts.pop().unwrap()));
            } else {
                let mut joined = Vec::new();
                for (i, part) in parts.into_iter().enumerate() {
                    if i != 0 {
                        joined.push(b' ');
                    }
                    joined.extend_from_slice(&part.value());
                }
                terms.push(TagTerm::Joined(joined));
            }
        }
        Ok(terms)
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
    // The legacy bracket grammar accepts two numbers or three numbers
    // and a GEO unit. A term in a numeric position fails immediately,
    // before a later parameter, and before resolving the field itself.
    fn legacy_bracket(&mut self, mut at: usize, name: &[u8]) -> io::Result<Vec<&'q [u8]>> {
        let mut words = Vec::with_capacity(2);
        let close = self.at - 1;
        loop {
            at = lexer::skip(self.q, at, 1);
            if at == close && matches!(words.len(), 2 | 4) {
                return Ok(words);
            }
            let start = at;
            if self.q.get(at) == Some(&b'(') && words.len() < 2 {
                at = lexer::skip(self.q, at + 1, 1);
            }
            if self.q.get(at) == Some(&b'-') && lexer::number_end(self.q, at, 1) == at {
                at = lexer::skip(self.q, at + 1, 1);
            }
            let number = lexer::number_end(self.q, at, 1);
            let term = lexer::term_end(self.q, at);
            let end = number.max(term);
            let valid = match words.len() {
                0..=2 => number > at && number >= term,
                3 => term > number,
                _ => false,
            };
            if !valid {
                return Err(self.unexpected(at, words.last().copied().unwrap_or(name)));
            }
            self.last = at..end;
            words.push(&self.q[start..end]);
            at = end;
        }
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
        let syntax = || {
            let lookahead = lexer::skip(self.q, value_start, self.options.dialect);
            if lookahead == self.q.len() {
                self.syntax(start, name)
            } else {
                self.unexpected(lookahead, name)
            }
        };
        if self.options.dialect == 1 {
            return Err(syntax());
        }
        let field = self
            .idx
            .schema
            .fields
            .iter()
            .position(|field| field.name == name)
            .ok_or_else(|| field_error("Unknown field", start, name))?;
        if !matches!(operator, b"<" | b"<=" | b">" | b">=" | b"==" | b"!=") {
            return Err(syntax());
        }
        let parameter = at + usize::from(matches!(self.q.get(at), Some(b'+' | b'-')));
        at = if self.q.get(parameter) == Some(&b'$') {
            lexer::term_end(self.q, parameter + 1)
        } else {
            lexer::number_end(self.q, at, self.options.dialect)
        };
        let value = &self.q[value_start..at];
        let number = Number::parse(value, self.options.dialect).ok_or_else(syntax)?;
        if !matches!(self.idx.schema.fields[field].kind, FieldKind::Numeric) {
            return Err(field_error("Expected a NUMERIC field", start, name));
        }
        self.at = at;
        self.last = value_start..at;
        let Some(number) = self.bind(number.resolve(self.parameters)) else {
            return Ok(Some(Node::Empty));
        };
        let (lo, hi) = match operator {
            b"<" => ((f64::NEG_INFINITY, true), (number, false)),
            b"<=" => ((f64::NEG_INFINITY, true), (number, true)),
            b">" => ((number, false), (f64::INFINITY, true)),
            b">=" => ((number, true), (f64::INFINITY, true)),
            _ => ((number, true), (number, true)),
        };
        let node = Node::Numeric { field, lo, hi };
        Ok(Some(if operator == b"!=" {
            Node::Not(Box::new(node))
        } else {
            node
        }))
    }
}
pub(super) fn split(raw: &[u8], separator: u8) -> impl Iterator<Item = &[u8]> {
    let mut escaped = false;
    raw.split(move |&byte| {
        let split = byte == separator && !escaped;
        escaped = !escaped && byte == b'\\';
        split
    })
}
fn term<'q>(raw: &'q [u8], offset: usize, dialect: u8) -> io::Result<Term<'q>> {
    let make = |raw: &'q [u8], kind: TermKind, quoted: bool| {
        if dialect >= 2
            && !quoted
            && let Some(name) = raw.strip_prefix(b"$")
        {
            Term {
                raw: name,
                kind,
                source: TermSource::Parameter,
            }
        } else {
            Term {
                raw,
                kind,
                source: if kind == TermKind::Glob {
                    TermSource::Wildcard
                } else {
                    TermSource::Query
                },
            }
        }
    };
    if let Some(pattern) = raw.strip_prefix(b"w").and_then(unquote) {
        return Ok(make(
            pattern,
            if dialect >= 2 {
                TermKind::Glob
            } else {
                TermKind::Never
            },
            false,
        ));
    }
    let fuzzy = raw.iter().take_while(|&&byte| byte == b'%').count();
    if fuzzy > 0 {
        if fuzzy > 3 {
            return Err(field_error("Syntax error", offset + 3, b""));
        }
        if raw.len() <= fuzzy * 2 || !raw.ends_with(&raw[..fuzzy]) {
            return Err(field_error("Syntax error", offset, raw));
        }
        return Ok(make(
            &raw[fuzzy..raw.len() - fuzzy],
            TermKind::Fuzzy(fuzzy as u8),
            false,
        ));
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
        let quoted = (dialect >= 2).then(|| unquote(raw)).flatten();
        return Ok(make(
            quoted.unwrap_or(raw),
            TermKind::Affix { leading, trailing },
            quoted.is_some(),
        ));
    }
    Ok(make(raw, TermKind::Word, false))
}

fn unquote(raw: &[u8]) -> Option<&[u8]> {
    (raw.len() >= 2 && matches!(raw.first(), Some(b'\'' | b'"')) && raw.first() == raw.last())
        .then(|| &raw[1..raw.len() - 1])
}

// Bracket grammar consumes numeric/parameter primitives rather than whitespace
// words. In particular, adjacent placeholders remain separate inputs. Prefix
// '(' and a standalone minus belong to the following numeric primitive.
fn bracket_words(raw: &[u8], dialect: u8) -> Vec<&[u8]> {
    let mut words = Vec::new();
    let mut at = 0;
    while at < raw.len() {
        at = lexer::skip(raw, at, dialect);
        if at == raw.len() {
            break;
        }
        let start = at;
        if raw[at] == b'(' {
            at = lexer::skip(raw, at + 1, dialect);
        }
        if raw.get(at) == Some(&b'-') && lexer::number_end(raw, at, dialect) == at {
            at = lexer::skip(raw, at + 1, dialect);
        }
        let end = lexer::word_end(raw, at, dialect);
        at = if end > at {
            end
        } else {
            (at + 1).min(raw.len())
        };
        words.push(&raw[start..at]);
    }
    words
}
