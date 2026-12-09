//! The query parser is shared by execution and diagnostics. Single terms borrow
//! the request; boolean nodes allocate only when they have multiple children.
use super::{FieldKind, QueryOptions, SearchIndex, invalid, text};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    ops::Bound,
};
mod explain;
mod parser;
mod pattern;
mod positional;

type Names<'a> = BTreeSet<&'a [u8]>;
pub(super) struct ScoreTerm {
    pub word: Vec<u8>,
    pub fields: Vec<usize>,
    pub idf: f64,
}
pub(super) enum ScorePart {
    Term(ScoreTerm),
    Virtual,
    Group {
        parts: Vec<ScorePart>,
        first: bool,
        eligible: Option<BTreeSet<u64>>,
    },
}
pub(super) type ScoreTerms = Vec<ScorePart>;
pub(super) struct QueryPlan<'a> {
    pub hits: Option<Names<'a>>,
    pub scoring: ScoreTerms,
    pub prefix_expansions_limited: bool,
    pub postings_read: usize,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum TermKind {
    Word,
    Affix { leading: bool, trailing: bool },
    Fuzzy(u8),
    Glob,
    Never,
}
#[derive(Clone, Copy)]
struct Term<'q> {
    raw: &'q [u8],
    kind: TermKind,
}
enum Node<'q> {
    Ignore,
    Empty,
    All,
    Term(Term<'q>),
    Exact(Term<'q>),
    Phrase(Vec<Term<'q>>),
    Scope(Vec<usize>, Box<Node<'q>>),
    Numeric {
        field: usize,
        lo: (f64, bool),
        hi: (f64, bool),
    },
    Tag {
        field: usize,
        terms: Vec<Term<'q>>,
    },
    And(Vec<Node<'q>>),
    Or(Vec<Node<'q>>),
    Not(Box<Node<'q>>),
    Optional(Box<Node<'q>>),
}

enum Selection<'a> {
    Ignore,
    All,
    Rows(Names<'a>),
}
impl<'a> Selection<'a> {
    fn and(self, rhs: Self) -> Self {
        match (self, rhs) {
            (Self::Ignore | Self::All, b) => b,
            (a, Self::Ignore | Self::All) => a,
            (Self::Rows(mut a), Self::Rows(b)) => {
                a.retain(|key| b.contains(key));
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
    pub(super) fn filter(&self, query: &[u8], options: QueryOptions) -> io::Result<QueryPlan<'_>> {
        let root = parser::parse(self, query, options)?;
        let mut evaluate = Evaluation {
            index: self,
            options,
            scoring: Vec::new(),
            prefix_expansions_limited: false,
            positional_work: 0,
            postings_read: 0,
        };
        let result = evaluate.node(&root, None, false)?;
        Ok(QueryPlan {
            hits: match result {
                Selection::All => None,
                Selection::Ignore => Some(Names::new()),
                Selection::Rows(rows) => Some(rows),
            },
            scoring: evaluate.scoring,
            prefix_expansions_limited: evaluate.prefix_expansions_limited,
            postings_read: evaluate.postings_read,
        })
    }
    /// Explain the actual parsed predicates without enumerating posting sets.
    pub fn explain(&self, query: &[u8], options: QueryOptions) -> io::Result<String> {
        let root = parser::parse(self, query, options)?;
        Ok(explain::render(self, &root, options))
    }
    fn numeric_range(&self, field: usize, lo: (f64, bool), hi: (f64, bool)) -> Names<'_> {
        let (lo, inclo) = (numeric_key(lo.0), lo.1);
        let (hi, inchi) = (numeric_key(hi.0), hi.1);
        if lo > hi || lo == hi && !(inclo && inchi) {
            return Names::new();
        }
        let bound = |number, inclusive| {
            if inclusive {
                Bound::Included((field, number))
            } else {
                Bound::Excluded((field, number))
            }
        };
        self.data
            .numbers
            .range((bound(lo, inclo), bound(hi, inchi)))
            .flat_map(|(_, rows)| rows.iter().map(Vec::as_slice))
            .collect()
    }
}

struct Evaluation<'i> {
    index: &'i SearchIndex,
    options: QueryOptions,
    scoring: ScoreTerms,
    prefix_expansions_limited: bool,
    positional_work: usize,
    postings_read: usize,
}
fn allows(scope: Option<&[usize]>, field: usize) -> bool {
    scope.is_none_or(|fields| fields.contains(&field))
}
impl<'i> Evaluation<'i> {
    fn node(
        &mut self,
        node: &Node<'_>,
        scope: Option<&[usize]>,
        gated: bool,
    ) -> io::Result<Selection<'i>> {
        let before = self.scoring.len();
        let result = self.node_inner(node, scope, gated)?;
        let gate = gated && matches!(node, Node::And(_) | Node::Phrase(_));
        if self.scoring.len() > before + 1 || gate && self.scoring.len() > before {
            let parts = self.scoring.split_off(before);
            let eligible = if gate {
                match &result {
                    Selection::Rows(rows) => Some(
                        rows.iter()
                            .map(|key| self.index.data.docs[*key].order)
                            .collect(),
                    ),
                    Selection::Ignore => Some(BTreeSet::new()),
                    Selection::All => None,
                }
            } else {
                None
            };
            self.scoring.push(ScorePart::Group {
                parts,
                first: false,
                eligible,
            });
        }
        Ok(result)
    }
    fn node_inner(
        &mut self,
        node: &Node<'_>,
        scope: Option<&[usize]>,
        gated: bool,
    ) -> io::Result<Selection<'i>> {
        Ok(match node {
            Node::Ignore => Selection::Ignore,
            Node::Empty => Selection::Rows(Names::new()),
            Node::All => {
                self.scoring.push(ScorePart::Virtual);
                Selection::All
            }
            Node::Term(term) => Selection::Rows(self.term(*term, scope, false, None)),
            Node::Exact(term) => Selection::Rows(self.term(*term, scope, true, None)),
            Node::Phrase(terms) => self.phrase(terms, scope, true, 0)?,
            Node::Scope(fields, child) => {
                let narrowed: Vec<_> = fields
                    .iter()
                    .copied()
                    .filter(|field| allows(scope, *field))
                    .collect();
                self.node(child, Some(&narrowed), gated)?
            }
            Node::Numeric { field, lo, hi } => {
                let rows = self.index.numeric_range(*field, *lo, *hi);
                self.postings_read = self.postings_read.saturating_add(rows.len());
                Selection::Rows(rows)
            }
            Node::Tag { field, terms } => {
                let mut names = Names::new();
                for term in terms {
                    names.extend(self.term(*term, None, true, Some(*field)));
                }
                Selection::Rows(names)
            }
            Node::And(children) => {
                if let Some(slop) = self
                    .options
                    .slop
                    .or(self.options.in_order.then_some(usize::MAX))
                {
                    let terms = children
                        .iter()
                        .map(|node| {
                            if let Node::Term(term) = node {
                                Some(*term)
                            } else {
                                None
                            }
                        })
                        .collect::<Option<Vec<_>>>();
                    if let Some(terms) = terms {
                        return self.phrase(&terms, scope, false, slop);
                    }
                }
                let mut result = Selection::Ignore;
                for child in children {
                    result = result.and(self.node(child, scope, false)?);
                }
                result
            }
            Node::Or(children) => {
                let mut result = Selection::Ignore;
                for child in children {
                    result = result.or(self.node(child, scope, true)?);
                }
                result
            }
            Node::Optional(child) => {
                self.node(child, scope, true)?;
                Selection::All
            }
            Node::Not(child) => {
                let before = self.scoring.len();
                let result = self.node(child, scope, false)?;
                self.scoring.truncate(before);
                match result {
                    Selection::Ignore => Selection::Ignore,
                    Selection::All => Selection::Rows(Names::new()),
                    Selection::Rows(excluded) => Selection::Rows(
                        self.index
                            .data
                            .docs
                            .keys()
                            .map(Vec::as_slice)
                            .filter(|key| !excluded.contains(key))
                            .collect(),
                    ),
                }
            }
        })
    }
    fn term(
        &mut self,
        term: Term<'_>,
        scope: Option<&[usize]>,
        exact: bool,
        tag: Option<usize>,
    ) -> Names<'i> {
        let index = self.index;
        let mut names = Names::new();
        if term.kind == TermKind::Never {
            return names;
        }
        let field_allowed = |i: usize| {
            tag.map_or_else(
                || allows(scope, i) && matches!(index.schema.fields[i].kind, FieldKind::Text),
                |field| field == i,
            ) && !index.schema.fields[i].options.noindex
        };
        if term.kind != TermKind::Word {
            let score_start = self.scoring.len();
            let literal = if term.kind == TermKind::Glob {
                std::borrow::Cow::Borrowed(term.raw)
            } else {
                text::unescape(term.raw)
            };
            let lower = text::lowercase(&literal);
            if matches!(term.kind, TermKind::Affix { .. })
                && pattern::length(&lower) < self.options.min_prefix
            {
                return names;
            }
            let mut expansions = BTreeSet::<&[u8]>::new();
            for (i, field) in index.schema.fields.iter().enumerate() {
                if !field_allowed(i) {
                    continue;
                }
                let needle = if field.options.case_sensitive {
                    literal.as_ref()
                } else {
                    lower.as_slice()
                };
                let prefix = match term.kind {
                    TermKind::Affix { leading: false, .. } => needle,
                    _ => b"",
                };
                for ((field, word), _) in index.data.terms.range((i, prefix.to_vec())..) {
                    if *field != i || !word.starts_with(prefix) {
                        break;
                    }
                    if word.starts_with(b"+") || !pattern::matches(term.kind, needle, word) {
                        continue;
                    }
                    expansions.insert(word);
                    if expansions.len() > self.options.max_expansions.saturating_add(1) {
                        expansions.pop_last();
                    }
                }
            }
            self.prefix_expansions_limited |= expansions.len() > self.options.max_expansions;
            for word in expansions.into_iter().take(self.options.max_expansions) {
                let mut fields = Vec::new();
                for i in 0..index.schema.fields.len() {
                    if !field_allowed(i) {
                        continue;
                    }
                    if let Some(rows) = index.data.terms.get(&(i, word.to_vec())) {
                        self.postings_read = self.postings_read.saturating_add(rows.len());
                        if tag.is_none() {
                            fields.push(i);
                        }
                        names.extend(rows.iter().map(Vec::as_slice));
                    }
                }
                if !fields.is_empty() {
                    self.score(word.to_vec(), fields);
                }
            }
            if self.scoring.len() > score_start + 1 {
                let parts = self.scoring.split_off(score_start);
                self.scoring.push(ScorePart::Group {
                    parts,
                    first: true,
                    eligible: None,
                });
            }
            return names;
        }
        let mut scoring = BTreeMap::<Vec<u8>, Vec<usize>>::new();
        for (i, field) in index.schema.fields.iter().enumerate() {
            if !field_allowed(i) {
                continue;
            }
            let raw = text::unescape(term.raw);
            let normalized = if field.options.case_sensitive {
                raw.into_owned()
            } else {
                text::lowercase(&raw)
            };
            let mut words = BTreeSet::from([normalized.clone()]);
            if tag.is_none() && !exact && !self.options.verbatim {
                if let Some(groups) = index.synonym_groups.get(&normalized) {
                    for &group in groups {
                        words.insert([b"+@".as_slice(), &index.schema.synonyms[group].0].concat());
                    }
                }
                if !field.options.nostem
                    && let Some(stem) = text::stem(&index.stemmer, &normalized)
                {
                    words.insert(stem[1..].to_vec());
                    words.insert(stem);
                }
            }
            for word in words {
                if let Some(rows) = index.data.terms.get(&(i, word.clone())) {
                    self.postings_read = self.postings_read.saturating_add(rows.len());
                    names.extend(rows.iter().map(Vec::as_slice));
                }
                if tag.is_none() {
                    scoring.entry(word).or_default().push(i);
                }
            }
        }
        for (word, fields) in scoring {
            self.score(word, fields);
        }
        names
    }
    fn score(&mut self, word: Vec<u8>, fields: Vec<usize>) {
        // The term's posting frequency and document frequency span every TEXT
        // field. A query's field mask only controls admission, not BM25's TF/IDF.
        let df = *self.index.data.term_documents.get(&word).unwrap_or(&0) as f64;
        let idf = (1. + (self.index.data.docs.len() as f64 - df + 0.5) / (df + 0.5)).ln();
        self.scoring
            .push(ScorePart::Term(ScoreTerm { word, fields, idf }));
    }
    fn phrase(
        &mut self,
        terms: &[Term<'_>],
        scope: Option<&[usize]>,
        exact: bool,
        slop: usize,
    ) -> io::Result<Selection<'i>> {
        let mut selected = Selection::Ignore;
        for term in terms {
            selected = selected.and(Selection::Rows(self.term(*term, scope, exact, None)));
        }
        let Selection::Rows(mut names) = selected else {
            return Ok(selected);
        };
        let mut failure = None;
        names.retain(|name| {
            match positional::matches(
                self.index,
                &self.index.data.docs[*name],
                terms,
                scope,
                exact,
                slop,
                self.options,
                &mut self.positional_work,
            ) {
                Ok(keep) => keep,
                Err(error) => {
                    failure = Some(error);
                    false
                }
            }
        });
        if let Some(error) = failure {
            return Err(error);
        }
        Ok(Selection::Rows(names))
    }
}
fn field_error(reason: &str, offset: usize, name: &[u8]) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!(
            "SEARCH_SYNTAX {reason} at offset {offset} near {}",
            String::from_utf8_lossy(name)
        ),
    )
}
