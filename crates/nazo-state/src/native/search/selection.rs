//! The query parser is shared by execution and diagnostics. Single terms borrow
//! the request; boolean nodes allocate only when they have multiple children.
use super::{FieldKind, QueryFilter, QueryOptions, SearchIndex, text};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    ops::Bound,
};
mod explain;
mod lexer;
mod parameters;
mod parser;
pub(super) mod pattern;
mod positional;
#[cfg(test)]
#[path = "../../../tests/unit/native/search/selection/tests.rs"]
mod tests;

use super::argument_error as invalid;

type Keys<'a> = BTreeSet<&'a [u8]>;

// A single posting is already sorted and unique. Only materialize keys for
// predicates that actually combine or modify sets.
pub(super) enum Names<'a> {
    Posting(&'a super::Posting, &'a SearchIndex, &'a (usize, Vec<u8>)),
    Keys(Keys<'a>),
}
impl<'a> FromIterator<&'a [u8]> for Names<'a> {
    fn from_iter<T: IntoIterator<Item = &'a [u8]>>(iter: T) -> Self {
        Self::Keys(iter.into_iter().collect())
    }
}
impl<'a> Names<'a> {
    pub(super) fn iter(&self) -> impl Iterator<Item = &'a [u8]> + '_ {
        let (posting, keys) = match self {
            Self::Posting(set, ..) => (Some(*set), None),
            Self::Keys(set) => (None, Some(set)),
        };
        posting
            .into_iter()
            .flatten()
            .map(|(_, key)| key.as_ref())
            .chain(keys.into_iter().flatten().copied())
    }
    pub(super) fn len(&self) -> usize {
        match self {
            Self::Posting(s, ..) => s.len(),
            Self::Keys(s) => s.len(),
        }
    }
    pub(super) fn contains(&self, key: &[u8]) -> bool {
        match self {
            Self::Posting(_, index, term) => index
                .data
                .docs
                .get(key)
                .and_then(|doc| doc.extras.as_ref())
                .is_some_and(|extras| extras.terms.binary_search(term).is_ok()),
            Self::Keys(s) => s.contains(key),
        }
    }
    fn into_keys(self) -> Keys<'a> {
        match self {
            Self::Posting(s, ..) => s.iter().map(|(_, key)| key.as_ref()).collect(),
            Self::Keys(s) => s,
        }
    }
}

pub(super) struct ScoreTerm {
    pub word: Vec<u8>,
    pub fields: Vec<usize>,
    pub idf: f64,
    pub documents: usize,
    pub tag: bool,
}
pub(super) enum ScorePart {
    Term(ScoreTerm),
    Virtual,
    Predicate {
        estimated: usize,
    },
    Geometry {
        estimated: usize,
    },
    Group {
        parts: Vec<ScorePart>,
        first: bool,
        union: bool,
        eligible: Option<BTreeSet<u64>>,
    },
    Weighted {
        factor: f64,
        parts: Vec<ScorePart>,
    },
}
pub(super) type ScoreTerms = Vec<ScorePart>;
pub(super) struct QueryPlan<'a> {
    pub hits: Option<Names<'a>>,
    pub scoring: ScoreTerms,
    pub prefix_expansions_limited: bool,
    pub postings_read: usize,
    pub rank_by_score: bool,
}
// Expansions are ordered by the query, not by dictionary bytes. The order
// is visible in both FT.EXPLAIN and the children of EXPLAINSCORE.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Expansion {
    Literal,
    Synonym(usize),
    Phonetic,
    Stem,
    PlainStem,
}

fn expand_word(
    index: &SearchIndex,
    options: QueryOptions,
    word: &[u8],
    phonetic: bool,
    stem: bool,
    mut add: impl FnMut(Expansion, Vec<u8>),
) {
    if options.expander.synonyms()
        && let Some(groups) = index.synonym_groups.get(word)
    {
        for &group in groups {
            add(
                Expansion::Synonym(group),
                [b"~".as_slice(), &index.schema.synonyms[group].0].concat(),
            );
        }
    }
    if options
        .expander
        .phonetics(phonetic && options.phonetic != Some(false))
        && let Some(expansion) = text::phonetic(word)
    {
        add(Expansion::Phonetic, expansion);
    }
    if stem
        && options.expander.stems()
        && let Some(stem) = text::stem(&options.language.unwrap_or(index.stemmer), word)
    {
        let plain = (&stem[1..] != word).then(|| stem[1..].to_vec());
        add(Expansion::Stem, stem);
        if let Some(plain) = plain {
            add(Expansion::PlainStem, plain);
        }
    }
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
    source: TermSource,
}
#[derive(Clone, Copy)]
enum TermSource {
    Query,
    Tag,
    Literal,
    Numeric,
    Parameter,
    ParameterNumber,
    Wildcard,
}
impl<'q> Term<'q> {
    fn value(self) -> std::borrow::Cow<'q, [u8]> {
        match self.source {
            TermSource::Query => lexer::unescape(self.raw),
            TermSource::Tag | TermSource::Wildcard => text::unescape(self.raw),
            TermSource::Literal | TermSource::Numeric | TermSource::ParameterNumber => {
                std::borrow::Cow::Borrowed(self.raw)
            }
            TermSource::Parameter => unreachable!("parameters are bound while parsing"),
        }
    }
    fn verbatim(self) -> bool {
        matches!(
            self.source,
            TermSource::Numeric | TermSource::ParameterNumber
        )
    }
    fn normalized(self, case_sensitive: bool) -> Vec<u8> {
        let value = self.value();
        if case_sensitive || matches!(self.source, TermSource::Numeric) {
            value.into_owned()
        } else {
            text::lowercase(&value)
        }
    }
}
// Only a TAG word list needs owned concatenation. Ordinary query terms and
// individual parameter values keep the same small borrowed representation.
enum TagTerm<'q> {
    Single(Term<'q>),
    Joined(Vec<u8>),
}
impl TagTerm<'_> {
    fn term(&self) -> Term<'_> {
        match self {
            Self::Single(term) => *term,
            Self::Joined(raw) => Term {
                raw,
                kind: TermKind::Word,
                source: TermSource::Literal,
            },
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Attributes {
    weight: Option<f64>,
    slop: Option<Option<u64>>,
    in_order: Option<bool>,
    phonetic: Option<bool>,
}

impl Attributes {
    fn apply(self, options: &mut QueryOptions, child: &Node<'_>) {
        if let Some(slop) = self.slop {
            options.slop = slop.map(|n| usize::try_from(n).unwrap_or(usize::MAX));
        }
        if let Some(in_order) = self.in_order {
            options.in_order = in_order;
        }
        if let Some(phonetic) = self.phonetic
            && child.is_term()
        {
            options.phonetic = Some(phonetic);
        }
    }
}

enum Node<'q> {
    Ignore,
    Empty,
    EmptyText,
    Missing(usize),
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
    Geo {
        field: usize,
        center: crate::native::GeoPoint,
        radius: f64,
        unit: &'static str,
    },
    GeoShape {
        field: usize,
        predicate: super::geometry::Predicate,
        wkt: Vec<u8>,
        shape: super::geometry::Shape,
    },
    Tag {
        field: usize,
        terms: Vec<TagTerm<'q>>,
    },
    And(Vec<Node<'q>>),
    Or(Vec<Node<'q>>),
    Not(Box<Node<'q>>),
    Optional(Box<Node<'q>>),
    Attributes(Attributes, Box<Node<'q>>),
}

impl Node<'_> {
    fn is_term(&self) -> bool {
        match self {
            Self::Term(_) | Self::Exact(_) => true,
            Self::Scope(_, child) => child.is_term(),
            _ => false,
        }
    }

    fn requires_score(&self) -> bool {
        match self {
            Self::EmptyText | Self::Term(_) | Self::Exact(_) | Self::Phrase(_) => true,
            Self::And(children) | Self::Or(children) => children.iter().any(Self::requires_score),
            Self::Scope(_, child) | Self::Not(child) | Self::Optional(child) => {
                child.requires_score()
            }
            Self::Attributes(attributes, child) => {
                // A weighted intersection exposes scores while dialect 4
                // preserves the document sequence as its default order.
                if attributes.weight.is_some_and(|weight| weight != 1.)
                    && matches!(child.as_ref(), Self::And(_) | Self::Phrase(_))
                {
                    false
                } else {
                    child.requires_score()
                }
            }
            _ => false,
        }
    }
}

impl ScorePart {
    pub(super) fn estimated_documents(&self, index: &SearchIndex) -> usize {
        match self {
            Self::Term(term) => term.documents,
            Self::Virtual => index.data.docs.len(),
            Self::Predicate { estimated } | Self::Geometry { estimated } => *estimated,
            Self::Group {
                parts, union: true, ..
            } => parts
                .iter()
                .map(|part| part.estimated_documents(index))
                .sum(),
            Self::Group { parts, .. } | Self::Weighted { parts, .. } => parts
                .iter()
                .map(|part| part.estimated_documents(index))
                .min()
                .unwrap_or(0),
        }
    }
    fn intersection_cost(&self, index: &SearchIndex) -> f64 {
        let count = self.estimated_documents(index) as f64;
        match self {
            Self::Group {
                parts,
                union: false,
                ..
            } => count / parts.len().max(1) as f64,
            Self::Weighted { parts, .. } => match parts.as_slice() {
                [part] => part.intersection_cost(index),
                _ => count / parts.len().max(1) as f64,
            },
            _ => count,
        }
    }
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
            (Self::Rows(a), Self::Rows(b)) => {
                let mut a = a.into_keys();
                a.retain(|key| b.contains(key));
                Self::Rows(Names::Keys(a))
            }
        }
    }
    fn or(self, rhs: Self) -> Self {
        match (self, rhs) {
            (Self::Ignore, b) => b,
            (a, Self::Ignore) => a,
            (Self::All, _) | (_, Self::All) => Self::All,
            (Self::Rows(a), Self::Rows(b)) => {
                if a.len() == 0 {
                    return Self::Rows(b);
                }
                let mut a = a.into_keys();
                a.extend(b.iter());
                Self::Rows(Names::Keys(a))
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
    pub(super) fn filter(
        &self,
        query: &[u8],
        options: QueryOptions,
        filters: &[QueryFilter<'_>],
        parameters: Option<&super::QueryParameters<'_>>,
    ) -> io::Result<QueryPlan<'_>> {
        options.check_deadline()?;
        let root = self.query_root(query, options, filters, parameters)?;
        self.validate_query(&root, options)?;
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
                Selection::Ignore => Some(Names::Keys(Keys::new())),
                Selection::Rows(rows) => Some(rows),
            },
            scoring: evaluate.scoring,
            prefix_expansions_limited: evaluate.prefix_expansions_limited,
            postings_read: evaluate.postings_read,
            rank_by_score: !options.optimize.unwrap_or(options.dialect >= 4)
                || root.requires_score(),
        })
    }
    /// Explain the actual parsed predicates without enumerating posting sets.
    pub fn explain(&self, query: &[u8], options: QueryOptions) -> io::Result<String> {
        self.explain_with_filters(query, options, &[])
    }
    pub fn explain_with_filters(
        &self,
        query: &[u8],
        options: QueryOptions,
        filters: &[QueryFilter<'_>],
    ) -> io::Result<String> {
        self.explain_with_parameters(query, options, filters, None)
    }
    pub fn explain_with_parameters(
        &self,
        query: &[u8],
        options: QueryOptions,
        filters: &[QueryFilter<'_>],
        parameters: Option<&super::QueryParameters<'_>>,
    ) -> io::Result<String> {
        let root = self.query_root(query, options, filters, parameters)?;
        self.validate_query(&root, options)?;
        Ok(explain::render(self, &root, options))
    }
    fn validate_query(&self, root: &Node<'_>, options: QueryOptions) -> io::Result<()> {
        parser::validate(self, root)?;
        if self.schema.source != super::DocumentKind::Json || self.schema.options.no_offsets {
            return Ok(());
        }
        fn visit(
            index: &SearchIndex,
            node: &Node<'_>,
            scope: Option<&[usize]>,
            global: bool,
            local: bool,
        ) -> io::Result<()> {
            match node {
                Node::Scope(fields, child) => {
                    let fields = scope_fields(fields, scope);
                    return visit(index, child, Some(&fields), global, local);
                }
                Node::Attributes(attributes, child) => {
                    return visit(
                        index,
                        child,
                        scope,
                        global,
                        attributes.slop.is_some_and(|slop| slop.is_some())
                            || attributes.in_order.is_some(),
                    );
                }
                Node::And(_) | Node::Phrase(_) | Node::Exact(_) if global || local => {
                    if let Some((_, field)) = index
                        .schema
                        .fields
                        .iter()
                        .enumerate()
                        .find(|(i, field)| allows(scope, *i) && field.options.undefined_order)
                    {
                        return Err(invalid(format!(
                            "SEARCH_ORDER_OPTION_BAD slop/inorder are not supported for field with undefined ordering `{}`",
                            String::from_utf8_lossy(&field.name)
                        )));
                    }
                }
                _ => {}
            }
            match node {
                Node::And(children) | Node::Or(children) => {
                    for child in children {
                        visit(index, child, scope, global, false)?;
                    }
                }
                Node::Not(child) | Node::Optional(child) => {
                    visit(index, child, scope, global, false)?
                }
                _ => {}
            }
            Ok(())
        }
        visit(
            self,
            root,
            None,
            options.slop.is_some() || options.in_order,
            false,
        )
    }
    fn query_root<'q>(
        &self,
        query: &'q [u8],
        options: QueryOptions,
        filters: &[QueryFilter<'_>],
        parameters: Option<&super::QueryParameters<'q>>,
    ) -> io::Result<Node<'q>> {
        let root = parser::parse(self, query, options, parameters)?;
        if filters.is_empty() {
            return Ok(root);
        }
        let mut children = Vec::with_capacity(filters.len() + 1);
        // Legacy numeric predicates are installed first, followed by geo
        // predicates. Each becomes the leading intersection child. The stable
        // order remains observable when equally selective children are scored.
        for filter in filters
            .iter()
            .filter(|filter| matches!(filter, QueryFilter::Numeric { .. }))
            .chain(
                filters
                    .iter()
                    .filter(|filter| matches!(filter, QueryFilter::Geo { .. })),
            )
        {
            let (name, geo) = match filter {
                QueryFilter::Numeric { field, .. } => (*field, false),
                QueryFilter::Geo { field, .. } => (*field, true),
            };
            let Some((field, definition)) = self.schema.field(name) else {
                if options.dialect == 1 {
                    children.push(Node::Empty);
                    continue;
                }
                let name = String::from_utf8_lossy(name);
                return Err(invalid(if geo {
                    format!("SEARCH_QUERY_BAD Unknown Field, field: {name}")
                } else {
                    format!("SEARCH_QUERY_BAD Unknown Field '{name}'")
                }));
            };
            let compatible = matches!(
                (geo, &definition.kind),
                (true, FieldKind::Geo) | (false, FieldKind::Numeric)
            );
            if !compatible {
                if options.dialect == 1 {
                    children.push(Node::Empty);
                    continue;
                }
                return Err(invalid(format!(
                    "SEARCH_QUERY_BAD Field is not a {} field, field: {}",
                    if geo { "geo" } else { "numeric" },
                    String::from_utf8_lossy(name)
                )));
            }
            children.push(match *filter {
                QueryFilter::Numeric { lower, upper, .. } => {
                    if lower.0.is_nan() || upper.0.is_nan() {
                        Node::Empty
                    } else {
                        Node::Numeric {
                            field,
                            lo: lower,
                            hi: upper,
                        }
                    }
                }
                QueryFilter::Geo {
                    center,
                    radius,
                    unit,
                    ..
                } => {
                    if !(-180. ..=180.).contains(&center.longitude)
                        || !(-90. ..=90.).contains(&center.latitude)
                    {
                        return Err(invalid("SEARCH_SYNTAX Invalid GeoFilter lat/lon"));
                    }
                    if radius <= 0. {
                        return Err(invalid("SEARCH_SYNTAX Invalid GeoFilter radius"));
                    }
                    Node::Geo {
                        field,
                        center,
                        radius,
                        unit,
                    }
                }
            });
        }
        children.reverse();
        match root {
            Node::All => {}
            Node::And(original) => children.extend(original),
            original => children.push(original),
        }
        Ok(if children.len() == 1 {
            children.pop().unwrap()
        } else {
            Node::And(children)
        })
    }
    fn numeric_range(
        &self,
        field: usize,
        lo: (f64, bool),
        hi: (f64, bool),
        options: QueryOptions,
    ) -> io::Result<Keys<'_>> {
        if lo.0.is_nan() || hi.0.is_nan() {
            return Ok(Keys::new());
        }
        let (lo, inclo) = (numeric_key(lo.0), lo.1);
        let (hi, inchi) = (numeric_key(hi.0), hi.1);
        if lo > hi || lo == hi && !(inclo && inchi) {
            return Ok(Keys::new());
        }
        let bound = |number, inclusive| {
            if inclusive {
                Bound::Included((field, number))
            } else {
                Bound::Excluded((field, number))
            }
        };
        let mut names = Keys::new();
        extend_names(
            &mut names,
            self.data
                .numbers
                .range((bound(lo, inclo), bound(hi, inchi)))
                .flat_map(|(_, rows)| rows.iter().map(Vec::as_slice)),
            options,
        )?;
        Ok(names)
    }
}

fn extend_names<'a>(
    target: &mut Keys<'a>,
    names: impl IntoIterator<Item = &'a [u8]>,
    options: QueryOptions,
) -> io::Result<()> {
    for (i, name) in names.into_iter().enumerate() {
        if i & 255 == 0 {
            options.check_deadline()?;
        }
        target.insert(name);
    }
    Ok(())
}

struct Evaluation<'i> {
    index: &'i SearchIndex,
    options: QueryOptions,
    scoring: ScoreTerms,
    prefix_expansions_limited: bool,
    positional_work: usize,
    postings_read: usize,
}
fn scope_fields<'a>(fields: &'a [usize], scope: Option<&[usize]>) -> std::borrow::Cow<'a, [usize]> {
    if scope.is_none() {
        return fields.into();
    }
    fields
        .iter()
        .copied()
        .filter(|&field| allows(scope, field))
        .collect()
}

fn allows(scope: Option<&[usize]>, field: usize) -> bool {
    scope.is_none_or(|fields| fields.contains(&field))
}
fn expandable(index: &SearchIndex, scope: Option<&[usize]>) -> bool {
    scope.is_none_or(|fields| {
        fields
            .iter()
            .any(|&field| !index.schema.fields[field].options.nostem)
    })
}
fn chinese_words(
    index: &SearchIndex,
    term: Term<'_>,
    options: QueryOptions,
    scope: Option<&[usize]>,
    exact: bool,
) -> Option<Vec<Vec<u8>>> {
    if exact
        || term.verbatim()
        || options.verbatim
        || !options.expander.stems()
        || term.kind != TermKind::Word
        || options.language.unwrap_or(index.stemmer) != text::Language::Chinese
        || !expandable(index, scope)
    {
        return None;
    }
    Some(text::chinese::tokens(&text::lowercase(&term.value())).collect())
}
impl<'i> Evaluation<'i> {
    fn node(
        &mut self,
        node: &Node<'_>,
        scope: Option<&[usize]>,
        gated: bool,
    ) -> io::Result<Selection<'i>> {
        self.options.check_deadline()?;
        let before = self.scoring.len();
        let result = self.node_inner(node, scope, gated)?;
        let gate = gated
            && matches!(
                node,
                Node::And(_)
                    | Node::Phrase(_)
                    | Node::Numeric { .. }
                    | Node::Geo { .. }
                    | Node::GeoShape { .. }
            );
        if self.scoring.len() > before + 1 || gate && self.scoring.len() > before {
            let parts = self.scoring.split_off(before);
            let eligible = if gate {
                match &result {
                    Selection::Rows(rows) => Some(
                        rows.iter()
                            .map(|key| self.index.data.docs[key].order)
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
                union: matches!(
                    node,
                    Node::Or(_)
                        | Node::Term(_)
                        | Node::Exact(_)
                        | Node::EmptyText
                        | Node::Tag { .. }
                ),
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
            Node::Empty => Selection::Rows(Names::Keys(Keys::new())),
            Node::EmptyText => Selection::Rows(self.term(
                Term {
                    raw: b"",
                    kind: TermKind::Word,
                    source: TermSource::Literal,
                },
                scope,
                true,
                None,
            )?),
            Node::Missing(field) => {
                let rows = self.index.data.missing.get(field);
                self.postings_read = self
                    .postings_read
                    .saturating_add(rows.map_or(0, BTreeSet::len));
                Selection::Rows(rows.into_iter().flatten().map(Vec::as_slice).collect())
            }
            Node::All => {
                self.scoring.push(ScorePart::Virtual);
                Selection::All
            }
            Node::Term(term) => Selection::Rows(self.term(*term, scope, false, None)?),
            Node::Exact(term) => Selection::Rows(self.term(*term, scope, true, None)?),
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
                let rows = self.index.numeric_range(*field, *lo, *hi, self.options)?;
                self.postings_read = self.postings_read.saturating_add(rows.len());
                self.scoring.push(ScorePart::Predicate {
                    estimated: rows.len(),
                });
                Selection::Rows(Names::Keys(rows))
            }
            Node::Geo {
                field,
                center,
                radius,
                unit,
            } => {
                let meters = radius
                    * crate::native::GeoPoint::meters_per_unit(unit.as_bytes()).unwrap_or(1.);
                let mut candidates = Keys::new();
                if !meters.is_finite() || center.latitude.abs() > 85.05112878 {
                    candidates = self.index.numeric_range(
                        *field,
                        (f64::NEG_INFINITY, true),
                        (f64::INFINITY, true),
                        self.options,
                    )?;
                } else {
                    for (lo, hi) in center.query_ranges(meters, None).into_iter().flatten() {
                        candidates.extend(self.index.numeric_range(
                            *field,
                            (lo, true),
                            (hi, false),
                            self.options,
                        )?);
                    }
                }
                self.postings_read = self.postings_read.saturating_add(candidates.len());
                candidates.retain(|name| {
                    self.index.data.docs[*name]
                        .extras
                        .as_ref()
                        .and_then(|x| x.numbers.get(field))
                        .is_some_and(|values| {
                            values.iter().any(|score| {
                                center.distance(crate::native::GeoPoint::decode(*score)) <= meters
                            })
                        })
                });
                self.scoring.push(ScorePart::Predicate {
                    estimated: candidates.len(),
                });
                Selection::Rows(Names::Keys(candidates))
            }
            Node::GeoShape {
                field,
                predicate,
                shape,
                ..
            } => {
                let mut rows = Keys::new();
                if let Some(index) = self.index.data.geometry.get(field) {
                    for key in index.query(*predicate, shape) {
                        self.options.check_deadline()?;
                        rows.insert(key);
                    }
                }
                self.postings_read = self.postings_read.saturating_add(rows.len());
                self.scoring.push(ScorePart::Geometry {
                    estimated: rows.len(),
                });
                Selection::Rows(Names::Keys(rows))
            }
            Node::Tag { field, terms } => {
                if terms.iter().any(|term| {
                    let term = term.term();
                    term.kind == TermKind::Word && term.raw.is_empty()
                }) && !self.index.schema.fields[*field].options.index_empty
                {
                    return Err(invalid(
                        "SEARCH_SYNTAX Use `INDEXEMPTY` in field creation in order to index and query for empty strings",
                    ));
                }
                let mut result = Selection::Rows(Names::Keys(Keys::new()));
                for term in terms {
                    result = result.or(Selection::Rows(self.term(
                        term.term(),
                        None,
                        true,
                        Some(*field),
                    )?));
                }
                result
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
                let first = self.scoring.len();
                let mut result = Selection::Ignore;
                for child in children {
                    result = result.and(self.node(child, scope, false)?);
                }
                if !self.options.in_order {
                    let index = self.index;
                    self.scoring[first..].sort_by(|a, b| {
                        a.intersection_cost(index)
                            .total_cmp(&b.intersection_cost(index))
                    });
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
            Node::Attributes(attributes, child) => {
                let saved = self.options;
                attributes.apply(&mut self.options, child);
                let first = self.scoring.len();
                let result = self.node(child, scope, gated);
                self.options = saved;
                if let Some(factor) = attributes.weight {
                    fn literal<'a>(node: &Node<'a>) -> Option<Term<'a>> {
                        match node {
                            Node::Term(term) | Node::Exact(term) if term.kind == TermKind::Word => {
                                Some(*term)
                            }
                            Node::Scope(_, child) => literal(child),
                            _ => None,
                        }
                    }
                    fn weight(parts: &mut [ScorePart], word: &[u8], factor: f64) {
                        for part in parts {
                            match part {
                                ScorePart::Term(term) if term.word == word => {
                                    let old = std::mem::replace(part, ScorePart::Virtual);
                                    *part = ScorePart::Weighted {
                                        factor,
                                        parts: vec![old],
                                    };
                                }
                                ScorePart::Group { parts, .. } => weight(parts, word, factor),
                                _ => {}
                            }
                        }
                    }
                    if let Some(word) = literal(child) {
                        weight(&mut self.scoring[first..], &word.normalized(false), factor);
                    } else if self.scoring.len() > first {
                        let parts = self.scoring.split_off(first);
                        self.scoring.push(ScorePart::Weighted { factor, parts });
                    }
                }
                result?
            }
            Node::Not(child) => {
                let before = self.scoring.len();
                let result = self.node(child, scope, false)?;
                self.scoring.truncate(before);
                match result {
                    Selection::Ignore => Selection::Ignore,
                    Selection::All => Selection::Rows(Names::Keys(Keys::new())),
                    Selection::Rows(excluded) => Selection::Rows(
                        self.index
                            .data
                            .docs
                            .keys()
                            .map(AsRef::as_ref)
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
    ) -> io::Result<Names<'i>> {
        let exact = exact || term.verbatim();
        let index = self.index;
        let mut names = Keys::new();
        if term.kind == TermKind::Never {
            return Ok(Names::Keys(names));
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
                term.value()
            };
            let lower = text::lowercase(&literal);
            if matches!(term.kind, TermKind::Affix { .. })
                && pattern::length(&lower) < self.options.min_prefix
            {
                return Ok(Names::Keys(names));
            }
            let mut expansions = BTreeSet::<&[u8]>::new();
            let mut sensitive = None;
            let mut folded = None;
            for (i, field) in index.schema.fields.iter().enumerate() {
                if !field_allowed(i) {
                    continue;
                }
                let (needle, prepared) = if field.options.case_sensitive {
                    (literal.as_ref(), &mut sensitive)
                } else {
                    (lower.as_slice(), &mut folded)
                };
                let matcher =
                    prepared.get_or_insert_with(|| pattern::Pattern::new(term.kind, needle.into()));
                let prefix = match term.kind {
                    TermKind::Affix { leading: false, .. } => needle,
                    _ => b"",
                };
                for ((field, word), _) in index.data.terms.range((i, prefix.to_vec())..) {
                    self.options.check_deadline()?;
                    if *field != i || !word.starts_with(prefix) {
                        break;
                    }
                    // Expansion postings share the searchable term dictionary.
                    // Their marker bytes are also valid literal document bytes.
                    if !matcher.matches(word) {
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
                        fields.push(i);
                        extend_names(
                            &mut names,
                            rows.iter().map(|(_, key)| key.as_ref()),
                            self.options,
                        )?;
                    }
                }
                if !fields.is_empty() {
                    self.score(word.to_vec(), fields, tag.is_some());
                }
            }
            if self.scoring.len() > score_start + 1 {
                let parts = self.scoring.split_off(score_start);
                self.scoring.push(ScorePart::Group {
                    parts,
                    first: true,
                    union: true,
                    eligible: None,
                });
            }
            return Ok(Names::Keys(names));
        }
        if let Some(i) = tag {
            if field_allowed(i) {
                let word = term.normalized(index.schema.fields[i].options.case_sensitive);
                let rows = index.data.terms.get_key_value(&(i, word.clone()));
                self.score(word, vec![i], true);
                if let Some((term, rows)) = rows {
                    self.postings_read = self.postings_read.saturating_add(rows.len());
                    return Ok(Names::Posting(rows, index, term));
                }
            }
            return Ok(Names::Keys(names));
        }
        let expand = !exact && !self.options.verbatim && expandable(index, scope);
        let mut scoring = BTreeMap::<Vec<u8>, (Expansion, Vec<usize>)>::new();
        for (i, field) in index.schema.fields.iter().enumerate() {
            if !field_allowed(i) {
                continue;
            }
            let normalized = term.normalized(field.options.case_sensitive);
            let mut add = |kind, word| {
                let (first, fields) = scoring.entry(word).or_insert_with(|| (kind, Vec::new()));
                // Marker bytes can also occur in literal terms. A posting
                // participates at most once per field, even for such aliases.
                *first = (*first).min(kind);
                if fields.last() != Some(&i) {
                    fields.push(i);
                }
            };
            if expand {
                expand_word(
                    index,
                    self.options,
                    &normalized,
                    field.options.phonetic,
                    scope.is_none() || !field.options.nostem,
                    &mut add,
                );
            }
            add(Expansion::Literal, normalized);
        }
        let scoped_expansion = scoring.len() > 1;
        let mut terms: Vec<_> = scoring.into_iter().collect();
        terms.sort_by_key(|(_, (kind, _))| *kind);
        for (word, (_, fields)) in terms {
            for &i in &fields {
                if let Some(rows) = index.data.terms.get(&(i, word.clone())) {
                    self.postings_read = self.postings_read.saturating_add(rows.len());
                    extend_names(
                        &mut names,
                        rows.iter().map(|(_, key)| key.as_ref()),
                        self.options,
                    )?;
                }
            }
            self.score(word, fields, false);
        }
        if let Some(words) = chinese_words(index, term, self.options, scope, exact) {
            let child = Node::And(
                words
                    .iter()
                    .map(|word| {
                        Node::Term(Term {
                            raw: word,
                            kind: TermKind::Word,
                            source: TermSource::Literal,
                        })
                    })
                    .collect(),
            );
            let saved = self.options;
            self.options.verbatim = true;
            // A first phrase expansion creates a global union. Existing
            // synonym/phonetic unions retain the original field mask.
            let selected = self.node(&child, scoped_expansion.then_some(scope).flatten(), true);
            self.options = saved;
            if let Selection::Rows(rows) = selected? {
                names.extend(rows.iter());
            }
        }
        Ok(Names::Keys(names))
    }
    fn score(&mut self, word: Vec<u8>, fields: Vec<usize>, tag: bool) {
        // The term's posting frequency and document frequency span every TEXT
        // field. A query's field mask only controls admission, not BM25's TF/IDF.
        let documents = if tag {
            fields
                .iter()
                .map(|&field| {
                    self.index
                        .data
                        .terms
                        .get(&(field, word.clone()))
                        .map_or(0, BTreeSet::len)
                })
                .sum()
        } else {
            self.index
                .data
                .term_documents
                .get(&word)
                .copied()
                .unwrap_or(0)
        };
        let df = documents as f64;
        let idf = (1. + (self.index.data.docs.len() as f64 - df + 0.5) / (df + 0.5)).ln();
        self.scoring.push(ScorePart::Term(ScoreTerm {
            word,
            fields,
            idf,
            documents,
            tag,
        }));
    }
    fn phrase(
        &mut self,
        terms: &[Term<'_>],
        scope: Option<&[usize]>,
        exact: bool,
        slop: usize,
    ) -> io::Result<Selection<'i>> {
        if terms.is_empty() {
            return Ok(Selection::Rows(Names::Keys(Keys::new())));
        }
        let mut selected = Selection::Ignore;
        for term in terms {
            selected = selected.and(Selection::Rows(self.term(*term, scope, exact, None)?));
        }
        let Selection::Rows(names) = selected else {
            return Ok(selected);
        };
        if names.len() == 0 {
            return Ok(Selection::Rows(names));
        }
        let mut names = names.into_keys();
        let targets = positional::targets(self, terms, scope, exact);
        // extract_if is lazy. Yield the first error as a removal so the
        // caller can stop immediately without rebuilding the candidate set.
        let failure = std::cell::Cell::new(None);
        for _ in names.extract_if(.., |name| {
            match positional::matches(
                self,
                &self.index.data.docs[*name],
                &targets,
                scope,
                exact,
                slop,
            ) {
                Ok(keep) => !keep,
                Err(error) => {
                    failure.set(Some(error));
                    true
                }
            }
        }) {
            if let Some(error) = failure.take() {
                return Err(error);
            }
        }
        Ok(Selection::Rows(Names::Keys(names)))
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
