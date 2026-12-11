//! A secondary index over Redis hash or JSON documents.
pub mod expression;
mod geometry;
mod graph;
pub use geometry::Coordinates;
pub mod order;
mod positions;
mod projection;
mod schema;
pub use schema::{Filter, IndexOptions};
mod quantized;
pub use quantized::Calibration;
#[cfg(test)]
mod cosine_query_tests;
mod scoring;
mod selection;
mod statistics;
#[cfg(test)]
mod token_origin_tests;
#[cfg(test)]
mod vector_score_tests;
#[cfg(test)]
mod vector_selection_tests;
pub use scoring::{ScoreExplanation, Scorer};
pub use statistics::{IndexErrors, IndexFailure, IndexStatistics};
mod presentation;
mod text;
pub use presentation::{SummaryOptions, TextMatches, TextPresentation, TextSpan};
use std::time::Instant;
pub use text::{Language, default_stopwords};
pub fn validate_language(language: &str) -> io::Result<()> {
    text::stemmer(language).map(|_| ())
}

/// Query admission and expansion bounds. The command service takes one
/// configuration snapshot per query; embedded callers may choose their own.
#[derive(Clone, Copy)]
pub struct QueryOptions {
    pub language: Option<Language>,
    pub scorer: Scorer,
    pub explain_scores: bool,
    /// Preserve scores even when the dialect allows an unranked result stream.
    pub scores_requested: bool,
    pub dialect: u8,
    pub min_prefix: usize,
    pub max_expansions: usize,
    pub verbatim: bool,
    pub no_stopwords: bool,
    pub slop: Option<usize>,
    pub in_order: bool,
    pub phonetic: Option<bool>,
    pub expander: Expander,
    /// Override the dialect's query optimization mode.
    pub optimize: Option<bool>,
    /// A caller-selected execution deadline. None avoids clock reads.
    pub deadline: Option<Instant>,
    /// Retain resolved terms only when the caller will render text fragments.
    pub collect_text_matches: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Expander {
    #[default]
    Default,
    Stem,
    Phonetic,
    Synonym,
    None,
}
impl Expander {
    pub fn parse(name: &[u8]) -> Self {
        match name {
            b"DEFAULT" => Self::Default,
            b"SBSTEM" => Self::Stem,
            b"PHONETIC" => Self::Phonetic,
            b"SYNONYM" => Self::Synonym,
            _ => Self::None,
        }
    }
    fn stems(self) -> bool {
        matches!(self, Self::Default | Self::Stem)
    }
    fn synonyms(self) -> bool {
        matches!(self, Self::Default | Self::Synonym)
    }
    fn phonetics(self, enabled: bool) -> bool {
        self == Self::Phonetic || self == Self::Default && enabled
    }
}

/// Typed predicates supplied by the legacy FILTER and GEOFILTER command
/// options. They are combined with the parsed expression before ranking or
/// vector selection, so they use the same posting sets as query predicates.
#[derive(Clone, Copy)]
pub enum QueryFilter<'a> {
    Numeric {
        field: &'a [u8],
        lower: (f64, bool),
        upper: (f64, bool),
    },
    Geo {
        field: &'a [u8],
        center: crate::native::GeoPoint,
        radius: f64,
        unit: &'static str,
    },
}

/// Query parameters remain distinct from source syntax. Geometry values, in
/// particular, are supplied as parameters rather than parsed query fragments.
pub type QueryParameters<'a> = BTreeMap<&'a [u8], &'a [u8]>;

impl Default for QueryOptions {
    fn default() -> Self {
        Self {
            language: None,
            scorer: Scorer::default(),
            explain_scores: false,
            scores_requested: true,
            dialect: 2,
            min_prefix: 2,
            max_expansions: 200,
            verbatim: false,
            no_stopwords: false,
            slop: None,
            in_order: false,
            phonetic: None,
            expander: Expander::default(),
            optimize: None,
            deadline: None,
            collect_text_matches: false,
        }
    }
}

impl QueryOptions {
    pub fn check_deadline(self) -> io::Result<()> {
        check_deadline(self.deadline)
    }
}

fn check_deadline(deadline: Option<Instant>) -> io::Result<()> {
    if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "SEARCH_TIMEOUT Timeout limit was reached",
        ));
    }
    Ok(())
}

/// Tokenization rules are captured with each indexed document. Changing the
/// runtime setting affects subsequent index notifications, including rebuilds.
#[derive(Clone, Copy)]
pub struct IndexingOptions {
    pub min_stem: u32,
    pub min_phonetic: u32,
}
impl Default for IndexingOptions {
    fn default() -> Self {
        Self {
            min_stem: 4,
            min_phonetic: 3,
        }
    }
}

pub struct QueryResults<'a> {
    pub matches: Vec<SearchMatch<'a>>,
    pub prefix_expansions_limited: bool,
    /// Posting entries visited while evaluating TEXT, TAG and NUMERIC filters.
    /// Vector graph work is deliberately not included in this counter.
    pub postings_read: usize,
    /// Whether default result order uses score rather than document sequence.
    pub rank_by_score: bool,
    pub text_matches: Option<TextMatches>,
}

#[derive(Clone, Copy)]
pub struct ShardStamp {
    pub(crate) epoch: u64,
    pub(crate) deadline: Option<Instant>,
}

impl ShardStamp {
    /// An adapter that always emits a complete snapshot can use this stamp.
    /// Epoch zero is never accepted as an unchanged native storage shard.
    pub fn uncached() -> Self {
        Self {
            epoch: 0,
            deadline: None,
        }
    }
}

use super::{DocumentPath, invalid, json};
use crate::DatabaseId;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    sync::Arc,
};

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum DocumentKind {
    Hash,
    Json,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Metric {
    Cosine,
    L2,
    Ip,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Algorithm {
    Flat,
    Hnsw,
    Vamana,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Precision {
    Float32,
    Float64,
    Float16,
    BFloat16,
    Int8,
    Uint8,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct VectorField {
    pub algorithm: Algorithm,
    pub metric: Metric,
    pub precision: Precision,
    pub dim: usize,
    pub m: usize,
    pub ef_build: usize,
    pub ef_search: usize,
    pub training: Option<usize>,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub enum FieldKind {
    Text,
    Tag(u8),
    Numeric,
    Geo,
    GeoShape(Coordinates),
    Vector(VectorField),
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct FieldOptions {
    #[serde(default)]
    pub has_alias: bool,
    #[serde(default)]
    pub undefined_order: bool,
    #[serde(default)]
    pub phonetic: bool,
    #[serde(default)]
    pub index_empty: bool,
    #[serde(default)]
    pub index_missing: bool,
    pub sortable: bool,
    pub unnormalized: bool,
    pub nostem: bool,
    pub noindex: bool,
    pub case_sensitive: bool,
    pub weight: f64,
}
impl Default for FieldOptions {
    fn default() -> Self {
        Self {
            has_alias: false,
            undefined_order: false,
            phonetic: false,
            index_empty: false,
            index_missing: false,
            sortable: false,
            unnormalized: false,
            nostem: false,
            noindex: false,
            case_sensitive: false,
            weight: 1.,
        }
    }
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Field {
    pub options: FieldOptions,
    pub source: Vec<u8>,
    pub name: Vec<u8>,
    pub kind: FieldKind,
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Schema {
    #[serde(default)]
    pub options: IndexOptions,
    #[serde(default)]
    pub identity: Vec<u8>,
    /// A new identifier for each CREATE, retained by live schema edits.
    #[serde(default)]
    pub incarnation: u64,
    pub language: String,
    pub stopwords: Vec<Vec<u8>>,
    #[serde(default)]
    pub models: BTreeMap<usize, Calibration>,
    #[serde(default)]
    pub synonyms: Vec<(Vec<u8>, Vec<Vec<u8>>)>,
    pub source: DocumentKind,
    pub prefixes: Vec<Vec<u8>>,
    pub fields: Vec<Field>,
}

impl Precision {
    fn norm_f32(self, coordinates: impl Iterator<Item = f32>) -> f32 {
        if self == Self::Float32 {
            coordinates
                .map(|value| f64::from(value) * f64::from(value))
                .sum::<f64>()
                .sqrt() as f32
        } else {
            coordinates.map(|value| value * value).sum::<f32>().sqrt()
        }
    }
    fn normalized(self, value: f32) -> f32 {
        match self {
            Self::Float16 => half::f16::from_f32(value).to_f32(),
            Self::BFloat16 => half::bf16::from_f32(value).to_f32(),
            _ => value,
        }
    }
    fn json_value(self, value: &Value) -> Option<f64> {
        let number = match self {
            Self::Int8 => {
                let bits = value
                    .as_i64()
                    .map(|n| n as u64)
                    .or_else(|| value.as_u64())?;
                f64::from(bits as i8)
            }
            Self::Uint8 => {
                let bits = value
                    .as_i64()
                    .map(|n| n as u64)
                    .or_else(|| value.as_u64())?;
                f64::from(bits as u8)
            }
            Self::Float64 => value.as_f64()?,
            Self::Float32 => f64::from(value.as_f64()? as f32),
            Self::Float16 => half::f16::from_f32(value.as_f64()? as f32).to_f64(),
            Self::BFloat16 => half::bf16::from_f32(value.as_f64()? as f32).to_f64(),
        };
        Some(number)
    }

    fn width(self) -> usize {
        match self {
            Self::Float32 => 4,
            Self::Float64 => 8,
            Self::Float16 | Self::BFloat16 => 2,
            Self::Int8 | Self::Uint8 => 1,
        }
    }
    pub fn decode(self, raw: &[u8], dim: usize) -> Option<Vec<f64>> {
        let width = self.width();
        if raw.len() != dim.checked_mul(width)? {
            return None;
        }
        raw.chunks_exact(width)
            .map(|x| {
                let n = match self {
                    Self::Float64 => f64::from_le_bytes(x.try_into().ok()?),
                    Self::Float32 => f64::from(f32::from_le_bytes(x.try_into().ok()?)),
                    Self::BFloat16 => f64::from(f32::from_bits(
                        u32::from(u16::from_le_bytes(x.try_into().ok()?)) << 16,
                    )),
                    Self::Float16 => {
                        half::f16::from_bits(u16::from_le_bytes(x.try_into().ok()?)).to_f64()
                    }
                    Self::Int8 => f64::from(x[0] as i8),
                    Self::Uint8 => f64::from(x[0]),
                };
                Some(n)
            })
            .collect()
    }
}

impl VectorField {
    fn json_vectors(
        self,
        field: usize,
        values: &[Value],
        bytes: &mut usize,
    ) -> io::Result<Vec<f64>> {
        let mut coordinates = Vec::new();
        // Redis distinguishes one JSONPath result from several. In the latter
        // case a malformed vector fails the document even after a valid one.
        // Some shape errors increment FT.INFO without a specific error code.
        let shape_error = || statistics::rejected(field, "Success (not an error)");
        for value in values.iter().filter(|value| !value.is_null()) {
            let Some(array) = value.as_array() else {
                return Err(if values.len() == 1 {
                    statistics::json_type(field, value)
                } else {
                    shape_error()
                });
            };
            if values.len() == 1 {
                let Some(first) = array.first() else {
                    return Err(statistics::rejected(
                        field,
                        "SEARCH_VALUE_BAD Empty array for vector field on JSON document",
                    ));
                };
                if !first.is_number() {
                    return Err(shape_error());
                }
            }
            if array.len() != self.dim {
                return Err(if values.len() == 1 {
                    statistics::rejected(
                        field,
                        format!(
                            "SEARCH_VECTOR_LEN_BAD Invalid vector length. Expected {}, got {}",
                            self.dim,
                            array.len()
                        ),
                    )
                } else {
                    shape_error()
                });
            }
            charge(bytes, 128 + self.dim * 12 + self.m * 16)?;
            coordinates.reserve(array.len());
            for (position, value) in array.iter().enumerate() {
                coordinates.push(self.precision.json_value(value).ok_or_else(|| {
                    statistics::rejected(
                        field,
                        format!("SEARCH_GENERIC Invalid vector element at index {position}"),
                    )
                })?);
            }
        }
        Ok(coordinates)
    }
}

#[test]
fn json_vector_path_validates_and_charges_every_non_null_row() {
    let v = VectorField {
        algorithm: Algorithm::Flat,
        metric: Metric::L2,
        precision: Precision::Float32,
        dim: 2,
        m: 16,
        ef_build: 200,
        ef_search: 10,
        training: None,
    };
    let one = serde_json::json!([1, 0]);
    let mut cost = 0;
    v.json_vectors(0, std::slice::from_ref(&one), &mut cost)
        .unwrap();
    let rows = [Value::Null, one.clone(), serde_json::json!([2, 0])];
    let mut used = 0;
    assert_eq!(
        v.json_vectors(0, &rows, &mut used).unwrap(),
        [1., 0., 2., 0.]
    );
    assert_eq!(used, cost * 2);
    let mut almost_full = INDEX_BUDGET - cost;
    assert!(v.json_vectors(0, &rows, &mut almost_full).is_err());
    assert_eq!(
        v.json_vectors(0, &[one, serde_json::json!([2, "x"])], &mut 0)
            .unwrap_err()
            .to_string(),
        "SEARCH_GENERIC Invalid vector element at index 1"
    );
}

#[derive(Clone, Copy)]
enum QueryNormalization {
    Legacy,
    Float32,
    Float64,
}

impl Metric {
    fn distance(self, precision: Precision, a: &[f64], b: &[f64]) -> f64 {
        if precision != Precision::Float64 {
            let pairs = || a.iter().zip(b).map(|(&x, &y)| (x as f32, y as f32));
            return f64::from(match self {
                Self::L2 => pairs().map(|(a, b)| (a - b) * (a - b)).sum(),
                Self::Ip => 1.0 - pairs().map(|(a, b)| a * b).sum::<f32>(),
                Self::Cosine => {
                    let x = precision.norm_f32(a.iter().map(|&value| value as f32));
                    let y = precision.norm_f32(b.iter().map(|&value| value as f32));
                    1. - pairs()
                        .map(|(a, b)| precision.normalized(a / x) * precision.normalized(b / y))
                        .sum::<f32>()
                }
            });
        }
        match self {
            Self::L2 => a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum(),
            Self::Ip => 1.0 - a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>(),
            Self::Cosine => {
                let x = a.iter().map(|a| a * a).sum::<f64>().sqrt();
                let y = b.iter().map(|b| b * b).sum::<f64>().sqrt();
                1. - a.iter().zip(b).map(|(a, b)| (a / x) * (b / y)).sum::<f64>()
            }
        }
    }

    fn distance_with_prepared_query(
        self,
        precision: Precision,
        a: &mut [f64],
        b: &[f64],
        query_normalization: &mut Option<QueryNormalization>,
    ) -> f64 {
        if self != Self::Cosine {
            return self.distance(precision, a, b);
        }
        // Reuse the decoded query's owned buffer only after an included FLAT
        // point is found. Keep exceptional queries intact for the old metric.
        let normalization = *query_normalization.get_or_insert_with(|| {
            if precision == Precision::Float64 {
                let x = a.iter().map(|a| a * a).sum::<f64>().sqrt();
                if x.is_finite() && x > 0. {
                    for value in a.iter_mut() {
                        *value /= x;
                    }
                    QueryNormalization::Float64
                } else {
                    QueryNormalization::Legacy
                }
            } else {
                let x = precision.norm_f32(a.iter().map(|&value| value as f32));
                if x.is_finite() && x > 0. {
                    for value in a.iter_mut() {
                        *value = f64::from(precision.normalized(*value as f32 / x));
                    }
                    QueryNormalization::Float32
                } else {
                    QueryNormalization::Legacy
                }
            }
        });
        match normalization {
            QueryNormalization::Legacy => self.distance(precision, a, b),
            QueryNormalization::Float32 => {
                let y = precision.norm_f32(b.iter().map(|&value| value as f32));
                f64::from(
                    1. - a
                        .iter()
                        .zip(b)
                        .map(|(&a, &b)| a as f32 * precision.normalized(b as f32 / y))
                        .sum::<f32>(),
                )
            }
            QueryNormalization::Float64 => {
                let y = b.iter().map(|b| b * b).sum::<f64>().sqrt();
                1. - a.iter().zip(b).map(|(a, b)| a * (b / y)).sum::<f64>()
            }
        }
    }
}

const INDEX_BUDGET: usize = 256 * 1024 * 1024;

fn charge(used: &mut usize, amount: usize) -> io::Result<()> {
    *used = used
        .checked_add(amount)
        .filter(|n| *n <= INDEX_BUDGET)
        .ok_or_else(|| invalid("ERR search index exceeds memory budget"))?;
    Ok(())
}
struct DocumentMetadata {
    score: f64,
    payload: Option<std::ops::Range<usize>>,
    missing: Vec<usize>,
    shapes: Vec<(usize, Arc<geometry::Shape>)>,
}
struct Document {
    extras: Option<Box<DocumentMetadata>>,
    length: usize,
    frequencies: BTreeMap<Vec<u8>, usize>,
    bytes: usize,
    shard: usize,
    source_shard: usize,
    name: Vec<u8>,
    raw: Arc<[u8]>,
    load_failed: std::sync::atomic::AtomicBool,
    fields: Vec<(Vec<u8>, Vec<u8>)>,
    terms: Vec<(usize, Vec<u8>)>,
    // Dimension-sized rows, one per non-null JSONPath match (one for HASH).
    vectors: BTreeMap<usize, Arc<[f64]>>,
    numbers: BTreeMap<usize, smallvec::SmallVec<[f64; 1]>>,
    order: u64,
    deadline: Option<Instant>,
    field_deadline: Option<u64>,
    legacy: bool,
}
#[derive(Clone, Copy)]
enum TextToken {
    Original,
    Stem,
    Expansion,
}
impl Document {
    fn text_term(
        &mut self,
        field: usize,
        word: Vec<u8>,
        weight: f64,
        origin: TextToken,
    ) -> io::Result<()> {
        // Generated terms can share bytes with original words. Account for
        // their origin while tokenizing, before the postings are deduplicated.
        let factor = if matches!(origin, TextToken::Stem) {
            0.2
        } else {
            1.
        };
        let frequency = ((weight as f32 * factor) as u32).max(1) as usize;
        if matches!(origin, TextToken::Original) {
            self.length += frequency;
        }
        charge(&mut self.bytes, 64 + word.len())?;
        *self.frequencies.entry(word.clone()).or_default() += frequency;
        self.terms.push((field, word));
        Ok(())
    }
    fn docscore(&self) -> f64 {
        self.extras.as_ref().map_or(1., |extras| extras.score)
    }
    fn payload(&self) -> Option<&[u8]> {
        self.extras
            .as_ref()?
            .payload
            .clone()
            .map(|range| &self.raw[range])
    }
    fn missing(&self) -> &[usize] {
        self.extras.as_ref().map_or(&[], |extras| &extras.missing)
    }
    fn shapes(&self) -> &[(usize, Arc<geometry::Shape>)] {
        self.extras.as_ref().map_or(&[], |extras| &extras.shapes)
    }
}

#[derive(Default)]
struct Data {
    length: usize,
    docs: BTreeMap<Vec<u8>, Document>,
    // Failed revisions are remembered like successful revisions: an unrelated
    // write in their shard must not reparse them or report another failure.
    rejected: BTreeMap<Vec<u8>, RejectedDocument>,
    // Cursors keep document IDs across key moves. Build this directory only
    // when a suspended pipeline needs to resolve those IDs again.
    sequences: Option<BTreeMap<u64, Vec<u8>>>,
    numbers: BTreeMap<(usize, u64), BTreeSet<Vec<u8>>>,
    geometry: BTreeMap<usize, geometry::Index>,
    terms: BTreeMap<(usize, Vec<u8>), BTreeSet<Vec<u8>>>,
    missing: BTreeMap<usize, BTreeSet<Vec<u8>>>,
    // One count per global TEXT term avoids rebuilding cross-field unions for
    // every BM25 leaf. Per-document frequencies already deduplicate fields.
    term_documents: BTreeMap<Vec<u8>, usize>,
    mutable_graphs: BTreeMap<usize, graph::Graph>,
    stamps: Vec<ShardStamp>,
    bytes: usize,
}
struct RejectedDocument {
    shard: usize,
    source_shard: usize,
    sequence: u64,
    display: Vec<u8>,
    raw: Arc<[u8]>,
    deadline: Option<Instant>,
    field_deadline: Option<u64>,
    legacy: bool,
}
impl RejectedDocument {
    fn bytes(&self) -> usize {
        128 + self.display.len() + self.raw.len()
    }
}

pub struct SearchIndex {
    schema: Schema,
    data: Data,
    counters: statistics::Counters,
    calibration_dirty: bool,
    garbage: Vec<Vec<u8>>,
    stemmer: Language,
    stopwords: BTreeSet<Vec<u8>>,
    synonym_groups: BTreeMap<Vec<u8>, Vec<usize>>,
}

pub struct Knn<'a> {
    pub field: &'a [u8],
    pub blob: &'a [u8],
    pub count: usize,
    pub ef: Option<usize>,
    pub range: Option<(f64, f64)>,
}
pub struct SearchMatch<'a> {
    pub explanation: Option<ScoreExplanation>,
    /// Physical source identity; multiple postings may share a display name.
    pub identity: &'a [u8],
    pub sequence: u64,
    failed: &'a std::sync::atomic::AtomicBool,
    pub score: f64,
    pub docscore: f64,
    pub payload: Option<&'a [u8]>,
    pub name: &'a [u8],
    pub distance: Option<f64>,
    pub fields: &'a [(Vec<u8>, Vec<u8>)],
    json_source: Option<&'a [u8]>,
    projection: Option<&'a [u8]>,
}

/// Scalar values retain numeric precision until the caller renders a reply.
pub enum SearchValue<'a> {
    Null,
    Number(f64),
    Bytes(std::borrow::Cow<'a, [u8]>),
}

/// Owned document fields loaded independently of committed index projections.
pub enum DocumentFields {
    Hash(Vec<(Vec<u8>, Vec<u8>)>),
    /// Keep the native typed document once. Its root rendering is borrowed;
    /// selected scalar values retain their original numeric precision.
    Json(Vec<u8>),
}
type BorrowedDocumentFields<'a> = (&'a [(Vec<u8>, Vec<u8>)], Option<&'a [u8]>);

fn content_fields<'a>(
    fields: &'a [(Vec<u8>, Vec<u8>)],
    json_source: Option<&'a [u8]>,
) -> io::Result<impl Iterator<Item = (&'a [u8], &'a [u8])>> {
    let root = json_source
        .map(json::body)
        .transpose()?
        .map(|value| (b"$".as_slice(), value));
    Ok(root.into_iter().chain(
        fields
            .iter()
            .map(|(name, value)| (name.as_slice(), value.as_slice())),
    ))
}

impl DocumentFields {
    pub fn len(&self) -> usize {
        match self {
            Self::Hash(fields) => fields.len(),
            Self::Json(_) => 1,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn iter(&self) -> io::Result<impl Iterator<Item = (&[u8], &[u8])>> {
        let (fields, json_source) = self.borrowed();
        content_fields(fields, json_source)
    }

    fn borrowed(&self) -> BorrowedDocumentFields<'_> {
        match self {
            Self::Hash(fields) => (fields, None),
            Self::Json(raw) => (&[], Some(raw)),
        }
    }
}

/// Test current content without copying fields that are outside a result page.
pub fn document_is_live(kind: DocumentKind, raw: &[u8], now: u64) -> io::Result<bool> {
    match kind {
        DocumentKind::Json if raw.starts_with(&[super::ESC, b'j']) => {
            json::body(raw)?;
            Ok(true)
        }
        DocumentKind::Hash
            if raw.first() == Some(&super::ESC)
                && raw
                    .get(1)
                    .is_some_and(|tag| matches!(tag, b'h' | b'H' | b'e' | b'E')) =>
        {
            // Counting an off-page hit needs no owned fields. The same visitor
            // validates the encoding and excludes expired hash fields.
            super::visit_hash_fields(raw, now, |_, _, _| Ok(())).map(|count| count != 0)
        }
        _ => Ok(false),
    }
}

/// Load one current field without copying the rest of the source document.
pub fn document_field(
    schema: &Schema,
    raw: &[u8],
    now: u64,
    name: &[u8],
    dialect: u8,
) -> io::Result<Option<expression::Value<'static>>> {
    let field = schema.fields.iter().find(|field| field.name == name);
    let source = field.map_or(name, |field| field.source.as_slice());
    match schema.source {
        DocumentKind::Json if raw.starts_with(&[super::ESC, b'j']) => {
            if !source.starts_with(b"$") {
                return Ok(None);
            }
            let Some(encoded) = json::project_fields(raw, &DocumentPath::parse(source)?)? else {
                return Ok(None);
            };
            let values = projection::json_values(&encoded)?;
            json_expression(&values, Some(encoded), false, dialect)
        }
        DocumentKind::Hash
            if raw.first() == Some(&super::ESC)
                && raw
                    .get(1)
                    .is_some_and(|tag| matches!(tag, b'h' | b'H' | b'e' | b'E')) =>
        {
            let mut result = None;
            super::visit_hash_fields(raw, now, |key, value, _| {
                if key == source {
                    result = Some(
                        if field.is_some_and(|field| matches!(field.kind, FieldKind::Numeric)) {
                            expression::Value::Number(super::parse_float(value)?)
                        } else {
                            expression::Value::Bytes(std::borrow::Cow::Owned(value.to_vec()))
                        },
                    );
                }
                Ok(())
            })?;
            Ok(result)
        }
        _ => Ok(None),
    }
}

/// Decode current document content for RETURN/LOAD, independently of index facts.
pub fn document_fields(
    kind: DocumentKind,
    raw: &[u8],
    now: u64,
) -> io::Result<Option<DocumentFields>> {
    match kind {
        DocumentKind::Json => {
            if !raw.starts_with(&[super::ESC, b'j']) {
                return Ok(None);
            }
            json::body(raw)?;
            Ok(Some(DocumentFields::Json(raw.to_vec())))
        }
        DocumentKind::Hash => {
            if raw.first() != Some(&super::ESC)
                || !raw
                    .get(1)
                    .is_some_and(|t| matches!(t, b'h' | b'H' | b'e' | b'E'))
            {
                return Ok(None);
            }
            let mut fields = Vec::new();
            super::visit_hash_fields(raw, now, |name, value, _| {
                fields.push((name.to_vec(), value.to_vec()));
                Ok(())
            })?;
            Ok((!fields.is_empty()).then_some(DocumentFields::Hash(fields)))
        }
    }
}

fn json_expression(
    values: &[Value],
    encoded: Option<Vec<u8>>,
    cached: bool,
    dialect: u8,
) -> io::Result<Option<expression::Value<'static>>> {
    use expression::{DualValue, Value as ExprValue};
    use std::borrow::Cow;
    let Some(first) = values.first() else {
        return Ok(None);
    };
    if cached && values.len() == 1 && !first.is_array() {
        return Ok((!first.is_null()).then(|| schema::json_value(first).into_owned()));
    }
    if cached || dialect >= 3 {
        let first_scalar = match first {
            Value::Array(values) => values.first(),
            value => Some(value),
        };
        let Some(first_scalar) = first_scalar else {
            return Ok(None);
        };
        let rendered = if dialect >= 3 {
            match encoded {
                Some(encoded) => encoded,
                None => serde_json::to_vec(values).map_err(io::Error::other)?,
            }
        } else {
            match search_value(first.clone()) {
                SearchValue::Bytes(value) => value.into_owned(),
                SearchValue::Number(value) => expression::format_number(value).into_bytes(),
                SearchValue::Null => b"null".to_vec(),
            }
        };
        return Ok(Some(ExprValue::Dual(Box::new(DualValue {
            value: schema::json_value(first_scalar).into_owned(),
            rendered: Cow::Owned(rendered),
            render_first: dialect < 3,
        }))));
    }
    Ok(Some(match search_value(first.clone()) {
        SearchValue::Bytes(value) => ExprValue::Bytes(value),
        SearchValue::Number(value) => ExprValue::Number(value),
        SearchValue::Null => ExprValue::Null,
    }))
}

impl SearchMatch<'_> {
    pub fn load_failed(&self) -> bool {
        self.failed.load(std::sync::atomic::Ordering::Relaxed)
    }
    pub fn mark_load_failed(&self) {
        self.failed
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
    pub fn with_fields<'a>(&'a self, fields: &'a DocumentFields) -> SearchMatch<'a> {
        let (fields, json_source) = fields.borrowed();
        SearchMatch {
            explanation: None,
            identity: self.identity,
            sequence: self.sequence,
            failed: self.failed,
            name: self.name,
            score: self.score,
            docscore: self.docscore,
            payload: self.payload,
            distance: self.distance,
            fields,
            json_source,
            projection: None,
        }
    }

    pub fn content_fields(&self) -> io::Result<impl Iterator<Item = (&[u8], &[u8])>> {
        content_fields(self.fields, self.json_source)
    }
    pub fn project(
        &self,
        schema: &Schema,
        name: &[u8],
    ) -> io::Result<Option<std::borrow::Cow<'_, [u8]>>> {
        self.project_value(schema, name).map(|value| {
            value.and_then(|value| match value {
                SearchValue::Null => None,
                SearchValue::Bytes(bytes) => Some(bytes),
                SearchValue::Number(number) => {
                    Some(std::borrow::Cow::Owned(number.to_string().into_bytes()))
                }
            })
        })
    }

    pub fn project_value(
        &self,
        schema: &Schema,
        name: &[u8],
    ) -> io::Result<Option<SearchValue<'_>>> {
        use std::borrow::Cow;
        let source = schema
            .fields
            .iter()
            .find(|f| f.name == name)
            .map_or(name, |f| f.source.as_slice());
        if let Some(raw) = self.json_source {
            if source == b"$" {
                return Ok(Some(SearchValue::Bytes(Cow::Borrowed(json::body(raw)?))));
            }
            if !source.starts_with(b"$") {
                return Ok(None);
            }
            return json::project_field(raw, &DocumentPath::parse(source)?).map(|value| {
                value.map(|value| match value {
                    json::ProjectedField::Number(number) => {
                        SearchValue::Number(number.as_f64().unwrap())
                    }
                    json::ProjectedField::Bytes(bytes) => SearchValue::Bytes(Cow::Owned(bytes)),
                    json::ProjectedField::Null => SearchValue::Null,
                })
            });
        }
        if self.projection.is_some() && schema.source == DocumentKind::Json {
            return Ok(self
                .projected_values(schema, name)?
                .and_then(|values| values.into_iter().next().map(search_value)));
        }
        if let Some((_, v)) = self.fields.iter().find(|(k, _)| k == source) {
            return Ok(Some(SearchValue::Bytes(Cow::Borrowed(v))));
        }
        if schema.source != DocumentKind::Json || !source.starts_with(b"$") {
            return Ok(None);
        }
        let Some((_, raw)) = self.fields.first() else {
            return Ok(None);
        };
        let obj: Value = serde_json::from_slice(raw).map_err(io::Error::other)?;
        let path = DocumentPath::parse(source)?;
        let vals = path.matches(&obj)?;
        Ok(vals.first().map(|v| match v {
            Value::Number(number) => SearchValue::Number(number.as_f64().unwrap()),
            Value::String(string) => SearchValue::Bytes(Cow::Owned(string.as_bytes().to_vec())),
            value => SearchValue::Bytes(Cow::Owned(value.to_string().into_bytes())),
        }))
    }

    fn projected_values(&self, schema: &Schema, name: &[u8]) -> io::Result<Option<Vec<Value>>> {
        if schema.source != DocumentKind::Json {
            return Ok(None);
        }
        let Some(raw) = self.projection else {
            return Ok(None);
        };
        let Some(field) = schema
            .fields
            .iter()
            .position(|field| field.name == name || field.source == name)
        else {
            return Ok(None);
        };
        let column = projection::columns(raw)?
            .into_iter()
            .find(|column| column.index == field);
        column
            .map(|column| projection::json_values(column.value))
            .transpose()
    }

    /// Materialize one lookup with its expression value and JSON reply value.
    /// `retained` selects the committed SORTABLE column, whose scalar fast path
    /// is independent of the query dialect. Multi-value columns keep both
    /// representations without copying them into each indexed document.
    pub fn project_expression(
        &self,
        schema: &Schema,
        name: &[u8],
        dialect: u8,
        retained: bool,
    ) -> io::Result<Option<expression::Value<'_>>> {
        use expression::Value as ExprValue;
        if retained
            && schema.fields.iter().any(|field| {
                field.name == name
                    && field.options.sortable
                    && matches!(field.kind, FieldKind::GeoShape(_))
            })
        {
            return Ok(None);
        }
        let numeric = schema
            .fields
            .iter()
            .any(|field| field.name == name && matches!(field.kind, FieldKind::Numeric));
        if schema.source != DocumentKind::Json {
            return self
                .project_value(schema, name)?
                .map(|value| match value {
                    SearchValue::Null => Ok(ExprValue::Null),
                    SearchValue::Number(value) => Ok(ExprValue::Number(value)),
                    SearchValue::Bytes(value) if numeric => {
                        super::parse_float(&value).map(ExprValue::Number)
                    }
                    SearchValue::Bytes(value) => Ok(ExprValue::Bytes(value)),
                })
                .transpose();
        }
        let cached = retained
            && self.projection.is_some()
            && schema
                .fields
                .iter()
                .any(|field| field.name == name && field.options.sortable);
        let (values, encoded) = if let Some(raw) = self.json_source {
            let source = schema
                .fields
                .iter()
                .find(|field| field.name == name)
                .map_or(name, |field| field.source.as_slice());
            if !source.starts_with(b"$") {
                return Ok(None);
            }
            let Some(encoded) = json::project_fields(raw, &DocumentPath::parse(source)?)? else {
                return Ok(None);
            };
            let values = projection::json_values(&encoded)?;
            (values, Some(encoded))
        } else {
            let Some(values) = self.projected_values(schema, name)? else {
                return Ok(None);
            };
            (values, None)
        };
        json_expression(&values, encoded, cached, dialect)
    }

    /// JSON dialects 3 and 4 expose all matched values while sorting and
    /// numeric expressions continue to consume the first indexed scalar.
    pub fn project_multiple(
        &self,
        schema: &Schema,
        name: &[u8],
    ) -> io::Result<Option<SearchValue<'_>>> {
        use std::borrow::Cow;
        if schema.source != DocumentKind::Json {
            return self.project_value(schema, name);
        }
        let source = schema
            .fields
            .iter()
            .find(|field| field.name == name)
            .map_or(name, |field| field.source.as_slice());
        if let Some(raw) = self.json_source {
            if !source.starts_with(b"$") {
                return Ok(None);
            }
            return json::project_fields(raw, &DocumentPath::parse(source)?)
                .map(|value| value.map(|bytes| SearchValue::Bytes(Cow::Owned(bytes))));
        }
        let Some(values) = self.projected_values(schema, name)? else {
            return Ok(None);
        };
        if values.is_empty() {
            return Ok(None);
        }
        Ok(Some(SearchValue::Bytes(Cow::Owned(
            serde_json::to_vec(&values).map_err(io::Error::other)?,
        ))))
    }

    pub fn project_sort_value(
        &self,
        schema: &Schema,
        name: &[u8],
    ) -> io::Result<Option<SearchValue<'_>>> {
        if let Some(values) = self.projected_values(schema, name)? {
            let multiple = values.len() > 1;
            let Some(first) = values.into_iter().next() else {
                return Ok(None);
            };
            return Ok(match first {
                Value::Null => multiple.then_some(SearchValue::Null),
                Value::Array(values) => values.into_iter().next().map(search_value),
                value => Some(search_value(value)),
            });
        }
        let value = self.project_value(schema, name)?;
        if schema
            .fields
            .iter()
            .any(|field| field.name == name && matches!(field.kind, FieldKind::Numeric))
        {
            return value
                .map(|value| match value {
                    SearchValue::Bytes(bytes) => {
                        super::parse_float(&bytes).map(SearchValue::Number)
                    }
                    value => Ok(value),
                })
                .transpose();
        }
        Ok(value)
    }
}

fn search_geo_point(raw: &[u8], field: usize) -> io::Result<super::GeoPoint> {
    let text = std::str::from_utf8(raw).map_err(|_| {
        statistics::rejected(
            field,
            "SEARCH_PARSE_ARGS Invalid geo string: not valid UTF-8",
        )
    })?;
    let (lon, lat) = text.split_once([',', ' ']).ok_or_else(|| {
        statistics::rejected(
            field,
            "SEARCH_PARSE_ARGS Invalid geo string: missing separator",
        )
    })?;
    let number = |text: &str| -> io::Result<f64> {
        let text = text.trim();
        let value = text.parse::<f64>().map_err(|error| {
            statistics::rejected(
                field,
                format!("SEARCH_PARSE_ARGS Invalid geo string {text:?}: {error}"),
            )
        })?;
        if !value.is_finite() {
            return Err(statistics::rejected(
                field,
                "SEARCH_PARSE_ARGS Geo coordinates must be finite",
            ));
        }
        Ok(value)
    };
    let (lon, lat) = (number(lon)?, number(lat)?);
    super::GeoPoint::new(lon, lat).map_err(|_| {
        statistics::rejected(
            field,
            format!("SEARCH_GEO_COORDINATES_INVALID Invalid geo coordinates: {lon:.6}, {lat:.6}"),
        )
    })
}

fn search_value(value: Value) -> SearchValue<'static> {
    use std::borrow::Cow;
    match value {
        Value::Null => SearchValue::Null,
        Value::Number(number) => SearchValue::Number(number.as_f64().unwrap()),
        Value::String(string) => SearchValue::Bytes(Cow::Owned(string.into_bytes())),
        value => SearchValue::Bytes(Cow::Owned(value.to_string().into_bytes())),
    }
}
pub struct IndexDocument<'a> {
    pub key: &'a [u8],
    pub value: &'a [u8],
    pub deadline: Option<Instant>,
    pub field_deadline: Option<u64>,
}
pub type ShardVisit<'a> = dyn FnMut(usize, Option<IndexDocument<'_>>) -> io::Result<bool> + 'a;
impl SearchIndex {
    /// Keep document and graph state when extending the same live schema.
    /// Existing field definitions and calibration must remain identical. This
    /// preserves loader failures for document IDs that were not reindexed.
    pub fn retain_documents(&mut self, mut previous: Self) {
        if self.schema.identity == previous.schema.identity
            && self.schema.incarnation == previous.schema.incarnation
        {
            self.counters = std::mem::take(&mut previous.counters);
        }
        if self.schema.identity == previous.schema.identity
            && self.schema.incarnation == previous.schema.incarnation
            && self.schema.source == previous.schema.source
            && self.schema.prefixes == previous.schema.prefixes
            && self.schema.language == previous.schema.language
            && self.schema.stopwords == previous.schema.stopwords
            && self.schema.models == previous.schema.models
            && self.schema.fields.starts_with(&previous.schema.fields)
        {
            self.data = std::mem::take(&mut previous.data);
            self.data.stamps.clear();
        }
    }

    /// Retain indexed facts while changing to a different snapshot provider.
    pub fn invalidate_snapshot(&mut self) {
        self.data.stamps.clear();
    }

    pub fn new(schema: Schema) -> io::Result<Self> {
        if schema.fields.is_empty() || schema.fields.len() > 1024 {
            return Err(invalid("ERR invalid search schema"));
        }
        let mut names = BTreeSet::new();
        for field in &schema.fields {
            if !names.insert(&field.name) {
                return Err(invalid("ERR duplicate field"));
            }
            if schema.source == DocumentKind::Json {
                DocumentPath::parse(&field.source)?;
            }
            if let FieldKind::Vector(v) = field.kind
                && (!(1..=super::MAX_VECTOR_DIMENSIONS).contains(&v.dim)
                    || !(if v.algorithm == Algorithm::Vamana {
                        2
                    } else {
                        4
                    }..=4096)
                        .contains(&v.m)
                    || !(1..=1000000).contains(&v.ef_build)
                    || !(1..=1000000).contains(&v.ef_search))
            {
                return Err(invalid("ERR invalid vector index parameters"));
            }
        }
        for (&i, model) in &schema.models {
            let Some(Field {
                kind: FieldKind::Vector(v),
                ..
            }) = schema.fields.get(i)
            else {
                return Err(invalid("ERR invalid quantizer field"));
            };
            let valid = match model {
                Calibration::Centered(means) => {
                    v.algorithm == Algorithm::Hnsw
                        && means.len() == v.dim
                        && means.iter().all(|v| v.is_finite())
                }
                Calibration::Global(lo, hi) => {
                    v.algorithm == Algorithm::Vamana && lo.is_finite() && hi.is_finite() && lo <= hi
                }
            };
            if !valid || v.training.is_none() {
                return Err(invalid("ERR invalid quantizer calibration"));
            }
        }
        if schema.synonyms.len() > 4096
            || schema.synonyms.iter().map(|(_, v)| v.len()).sum::<usize>() > 65536
        {
            return Err(invalid("ERR synonym catalog exceeds limit"));
        }
        let mut synonym_groups = BTreeMap::<Vec<u8>, Vec<usize>>::new();
        for (i, (_, members)) in schema.synonyms.iter().enumerate() {
            for word in members {
                synonym_groups.entry(word.clone()).or_default().push(i);
            }
        }
        let stemmer = text::stemmer(&schema.language)?;
        let stopwords = schema
            .stopwords
            .iter()
            .map(|s| text::lowercase(s))
            .collect();
        Ok(Self {
            stemmer,
            stopwords,
            synonym_groups,
            schema,
            data: Data::default(),
            counters: statistics::Counters::default(),
            calibration_dirty: false,
            garbage: Vec::new(),
        })
    }
    pub fn calibration_dirty(&self) -> bool {
        self.calibration_dirty
    }
    pub fn calibration_saved(&mut self) {
        self.calibration_dirty = false;
    }
    pub fn documents(&self) -> usize {
        self.data.docs.len()
    }
    pub fn schema(&self) -> &Schema {
        &self.schema
    }
    pub fn stopwords(&self) -> impl ExactSizeIterator<Item = &[u8]> {
        self.stopwords.iter().map(Vec::as_slice)
    }
    pub fn take_stale_sources(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.garbage)
    }

    fn parse_document(
        &self,
        shard: usize,
        name: &[u8],
        raw: Arc<[u8]>,
    ) -> io::Result<(Option<Document>, Vec<statistics::Rejection>)> {
        if raw.len() > 8 * 1024 * 1024 {
            return Err(invalid("ERR document exceeds search index limit"));
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(u64::MAX as u128) as u64;
        let raw = if projection::is_projection(&raw) {
            raw
        } else {
            Arc::<[u8]>::from(projection::capture(
                &self.schema,
                name,
                &raw,
                now,
                IndexingOptions::default(),
            )?)
        };
        let mut doc = Document {
            extras: None,
            length: 0,
            frequencies: BTreeMap::new(),
            bytes: 256 + raw.len() * 2 + name.len(),
            shard,
            source_shard: shard,
            name: name.to_vec(),
            raw: Arc::clone(&raw),
            load_failed: std::sync::atomic::AtomicBool::new(false),
            fields: Vec::new(),
            terms: Vec::new(),
            vectors: BTreeMap::new(),
            numbers: BTreeMap::new(),
            order: 0,
            deadline: None,
            field_deadline: None,
            legacy: false,
        };
        let indexing = projection::indexing_options(&raw)?;
        let columns = projection::columns(&raw)?;
        let metadata = columns
            .iter()
            .find(|column| column.index == projection::METADATA)
            .map(|column| projection::metadata(column.value))
            .transpose()?;
        if metadata.as_ref().is_some_and(|metadata| !metadata.admitted) {
            return Ok((None, Vec::new()));
        }
        let stemmer = metadata
            .as_ref()
            .and_then(|metadata| metadata.language)
            .map(text::stemmer)
            .transpose()?;
        let document_stemmer = stemmer.as_ref().unwrap_or(&self.stemmer);
        let mut warnings = Vec::new();
        let mut extras = DocumentMetadata {
            shapes: Vec::new(),
            score: metadata.as_ref().map_or(1., |metadata| metadata.score),
            payload: metadata
                .as_ref()
                .and_then(|metadata| metadata.payload)
                .map(|payload| {
                    let start = payload.as_ptr().addr() - raw.as_ptr().addr();
                    start..start + payload.len()
                }),
            missing: self
                .schema
                .fields
                .iter()
                .enumerate()
                .filter_map(|(i, field)| field.options.index_missing.then_some(i))
                .collect(),
        };
        for column in columns {
            let i = column.index;
            if i == projection::METADATA {
                continue;
            }
            if i == projection::SYNONYMS {
                let groups: Vec<(usize, Vec<u8>, usize)> =
                    serde_json::from_slice(column.value).map_err(io::Error::other)?;
                for (field, group, count) in groups {
                    if field >= self.schema.fields.len() || count > 8 * 1024 * 1024 {
                        return Err(invalid("ERR invalid projected synonym"));
                    }
                    let term = [b"~".as_slice(), group.as_slice()].concat();
                    charge(&mut doc.bytes, count.saturating_mul(term.len() + 64))?;
                    for _ in 0..count {
                        doc.text_term(
                            field,
                            term.clone(),
                            self.schema.fields[field].options.weight,
                            TextToken::Expansion,
                        )?;
                    }
                }
                continue;
            }
            let Some(field) = self.schema.fields.get(i) else {
                return Err(invalid("ERR projection field is absent from its schema"));
            };
            if column.expires.is_some_and(|at| at < now) {
                continue;
            }
            doc.field_deadline = doc.field_deadline.into_iter().chain(column.expires).min();
            extras.missing.retain(|&field| field != i);
            let mut strings = Vec::new();
            if self.schema.source == DocumentKind::Json {
                let values = projection::json_values(column.value)?;
                let Some(first) = values.first() else {
                    continue;
                };
                let display = match first {
                    Value::String(s) => s.as_bytes().to_vec(),
                    value => value.to_string().into_bytes(),
                };
                doc.fields.push((field.source.clone(), display));
                if field.options.noindex {
                    continue;
                }
                if let FieldKind::Vector(v) = field.kind {
                    let coordinates = v.json_vectors(i, &values, &mut doc.bytes)?;
                    if !coordinates.is_empty() {
                        doc.vectors.insert(i, coordinates.into());
                    }
                    continue;
                }
                if matches!(field.kind, FieldKind::GeoShape(_)) {
                    if values.len() > 1 {
                        return Err(statistics::rejected(
                            i,
                            "SEARCH_GENERIC GEOMETRY field does not support array type",
                        ));
                    }
                    match values.into_iter().next().unwrap() {
                        Value::String(value) => strings.push(value.into_bytes()),
                        Value::Null => {}
                        Value::Object(_) => {
                            return Err(statistics::rejected(
                                i,
                                "SEARCH_GENERIC Object type is not supported",
                            ));
                        }
                        value => return Err(statistics::json_type(i, &value)),
                    }
                } else if matches!(field.kind, FieldKind::Numeric) {
                    // A direct array and a multi-match path both index every
                    // number. Nulls are skipped; a non-numeric member rejects
                    // the complete document, never just that array element.
                    let direct_array = values.len() == 1 && values[0].is_array();
                    let multi_value = direct_array || values.len() > 1;
                    let values = if direct_array {
                        match values.into_iter().next().unwrap() {
                            Value::Array(values) => values,
                            _ => unreachable!(),
                        }
                    } else {
                        values
                    };
                    if direct_array && values.is_empty() && field.options.sortable {
                        return Err(statistics::rejected(
                            i,
                            "SEARCH_GENERIC Failed to get value from iterator",
                        ));
                    }
                    for value in values {
                        match value {
                            Value::Number(number) => strings.push(number.to_string().into_bytes()),
                            Value::Null => {}
                            value => {
                                return Err(if multi_value {
                                    statistics::rejected(
                                        i,
                                        "SEARCH_VALUE_BAD NUMERIC fields can only contain numeric or nulls",
                                    )
                                } else {
                                    statistics::json_type(i, &value)
                                });
                            }
                        }
                    }
                } else {
                    let multi_match = values.len() > 1;
                    for value in values {
                        let multi_value = multi_match || value.is_array();
                        let values = match value {
                            Value::Array(values) => {
                                if values.is_empty() && field.options.sortable {
                                    return Err(statistics::rejected(
                                        i,
                                        "SEARCH_GENERIC Failed to get value from iterator",
                                    ));
                                }
                                values
                            }
                            value => vec![value],
                        };
                        for value in values {
                            match value {
                                Value::String(s) => strings.push(s.into_bytes()),
                                Value::Bool(value)
                                    if !multi_value && matches!(field.kind, FieldKind::Tag(_)) =>
                                {
                                    strings.push(value.to_string().into_bytes())
                                }
                                Value::Null => {}
                                value => {
                                    return Err(if multi_value {
                                        statistics::rejected(
                                            i,
                                            "SEARCH_VALUE_BAD TEXT/TAG fields can only contain strings or nulls",
                                        )
                                    } else {
                                        statistics::json_type(i, &value)
                                    });
                                }
                            }
                        }
                    }
                }
            } else {
                if !doc.fields.iter().any(|(name, _)| *name == field.source) {
                    doc.fields
                        .push((field.source.clone(), column.value.to_vec()));
                }
                if field.options.noindex {
                    continue;
                }
                if let FieldKind::Vector(v) = field.kind {
                    charge(&mut doc.bytes, 128 + v.dim * 12 + v.m * 16)?;
                    let Some(vector) = v.precision.decode(column.value, v.dim) else {
                        return Err(statistics::rejected(
                            i,
                            format!(
                                "SEARCH_VECTOR_BLOB_SIZE_MISMATCH Could not add vector with blob size {} (expected size {})",
                                column.value.len(),
                                v.dim * v.precision.width()
                            ),
                        ));
                    };
                    doc.vectors.insert(i, vector.into());
                    continue;
                }
                strings.push(column.value.to_vec());
            }
            for value in strings {
                match field.kind {
                    FieldKind::Text => {
                        if value.is_empty() && field.options.index_empty {
                            charge(&mut doc.bytes, 128 + name.len())?;
                            doc.text_term(
                                i,
                                Vec::new(),
                                field.options.weight,
                                TextToken::Original,
                            )?;
                        }
                        for token in text::tokens_for(*document_stemmer, &value) {
                            charge(&mut doc.bytes, 128 + name.len() + token.len() * 2)?;
                            let term = text::lowercase(&token);
                            // Chinese indexing retains stopwords; query-level
                            // stopword admission still uses the index setting.
                            if *document_stemmer != Language::Chinese
                                && self.stopwords.contains(&term)
                            {
                                continue;
                            }
                            if field.options.phonetic
                                && term.len() >= indexing.min_phonetic as usize
                                && let Some(phonetic) = text::phonetic(&term)
                            {
                                charge(&mut doc.bytes, 128 + name.len() + phonetic.len() * 2)?;
                                doc.text_term(
                                    i,
                                    phonetic,
                                    field.options.weight,
                                    TextToken::Expansion,
                                )?;
                            }
                            if !field.options.nostem
                                && term.len() >= indexing.min_stem as usize
                                && let Some(stem) = text::stem(document_stemmer, &term)
                                && stem[1..] != term
                            {
                                charge(&mut doc.bytes, 128 + name.len() + stem.len() * 2)?;
                                doc.text_term(i, stem, field.options.weight, TextToken::Stem)?;
                            }
                            doc.text_term(i, term, field.options.weight, TextToken::Original)?;
                        }
                    }
                    FieldKind::Tag(sep) => {
                        for tag in value
                            .split(|&c| sep != 0 && c == sep)
                            .map(|tag| if sep == 0 { tag } else { tag.trim_ascii() })
                            .filter(|s| !s.is_empty() || field.options.index_empty)
                        {
                            charge(&mut doc.bytes, 128 + name.len() + tag.len() * 2)?;
                            doc.terms.push((
                                i,
                                if field.options.case_sensitive {
                                    tag.to_vec()
                                } else {
                                    text::lowercase(tag)
                                },
                            ));
                        }
                    }
                    FieldKind::Numeric => {
                        let Ok(n) = super::parse_float(&value) else {
                            return Err(statistics::rejected(
                                i,
                                format!(
                                    "SEARCH_NUMERIC_VALUE_INVALID Invalid numeric value: '{}'",
                                    String::from_utf8_lossy(&value)
                                ),
                            ));
                        };
                        charge(&mut doc.bytes, 128 + name.len())?;
                        doc.numbers.entry(i).or_default().push(n);
                    }
                    FieldKind::Geo => {
                        let point = search_geo_point(&value, i)?;
                        charge(&mut doc.bytes, 128 + name.len())?;
                        doc.numbers.entry(i).or_default().push(point.score());
                    }
                    FieldKind::GeoShape(coordinates) => {
                        if !warnings.is_empty() {
                            continue;
                        }
                        match geometry::Shape::parse(&value, coordinates) {
                            Ok(shape) => {
                                charge(&mut doc.bytes, shape.bytes() + 128 + name.len())?;
                                extras.shapes.push((i, Arc::new(shape)));
                            }
                            Err(message) => warnings.push(statistics::Rejection {
                                field: i,
                                message: format!(
                                    "SEARCH_VALUE_BAD Error indexing geoshape: {message}"
                                ),
                            }),
                        }
                    }
                    FieldKind::Vector(_) => unreachable!(),
                }
            }
        }
        if let Some(failure) = warnings.first() {
            // Geometry syntax is checked during non-text index insertion, after
            // all fields have passed type conversion. The first failed insert
            // keeps earlier postings and full-text terms, but later non-text
            // fields were never published. Their sortable source columns and
            // missing-field records still belong to the admitted document.
            doc.numbers.retain(|&field, _| field < failure.field);
            doc.vectors.retain(|&field, _| field < failure.field);
            doc.terms.retain(|(field, _)| {
                *field < failure.field || matches!(self.schema.fields[*field].kind, FieldKind::Text)
            });
        }
        for values in doc.numbers.values_mut() {
            values.sort_unstable_by(f64::total_cmp);
            values.dedup_by(|left, right| *left == *right);
        }
        if (extras.score as f32).to_bits() != 1f32.to_bits()
            || extras.payload.is_some()
            || !extras.missing.is_empty()
            || !extras.shapes.is_empty()
        {
            charge(
                &mut doc.bytes,
                std::mem::size_of::<DocumentMetadata>()
                    + extras.missing.capacity() * std::mem::size_of::<usize>()
                    + extras.shapes.capacity()
                        * std::mem::size_of::<(usize, Arc<geometry::Shape>)>()
                    + extras.missing.len() * (128 + name.len()),
            )?;
            doc.extras = Some(Box::new(extras));
        }
        doc.terms.sort_unstable();
        doc.terms.dedup();
        Ok((Some(doc), warnings))
    }

    /// Refresh from an atomic source snapshot. Cross-shard comparisons, decoding,
    /// graph edits and tokenization run after the storage guards are released.
    pub fn refresh(
        &mut self,
        snapshot: impl FnOnce(&[ShardStamp], &mut ShardVisit<'_>) -> io::Result<Vec<ShardStamp>>,
    ) -> io::Result<()> {
        struct Pending {
            shard: usize,
            source: Vec<u8>,
            display: Vec<u8>,
            projection: Arc<[u8]>,
            sequence: u64,
            legacy: bool,
        }
        struct Source {
            shard: usize,
            deadline: Option<Instant>,
            field_deadline: Option<u64>,
            legacy_raw: Option<Arc<[u8]>>,
        }
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis()
            .min(u64::MAX as u128) as u64;
        let legacy = self.data.stamps.is_empty()
            || self.data.docs.values().any(|doc| doc.legacy)
            || self.data.rejected.values().any(|doc| doc.legacy);
        let mut changes = BTreeMap::<Vec<u8>, Pending>::new();
        let mut sources = BTreeMap::<Vec<u8>, Source>::new();
        let mut seen = BTreeSet::new();
        let mut shards = BTreeSet::new();
        let mut charged = 0usize;
        let stamps = snapshot(&self.data.stamps, &mut |id, row| {
            let Some(row) = row else {
                shards.insert(id);
                return Ok(false);
            };
            if order::visit(row.key, row.value, &self.schema.identity, |record| {
                let source = record.source.into_owned();
                seen.insert(source.clone());
                changes.insert(
                    source.clone(),
                    Pending {
                        shard: id,
                        source,
                        display: record.display.to_vec(),
                        projection: Arc::from(record.projection),
                        sequence: record.sequence,
                        legacy: record.projection.is_empty(),
                    },
                );
            })? {
                return Ok(false);
            }
            if order::logical_key(row.key).is_none() {
                return Ok(false);
            }
            let kind = match self.schema.source {
                DocumentKind::Hash => {
                    row.value.first() == Some(&super::ESC)
                        && row
                            .value
                            .get(1)
                            .is_some_and(|t| matches!(t, b'h' | b'H' | b'e' | b'E'))
                        && super::hash_value_alive(row.value, now)?
                }
                DocumentKind::Json => row.value.starts_with(&[super::ESC, b'j']),
            };
            if !kind {
                return Ok(false);
            }
            charge(&mut charged, row.key.len() + 64)?;
            let legacy_raw = if legacy
                && DatabaseId(0).logical_key(row.key).is_some_and(|key| {
                    self.schema
                        .prefixes
                        .iter()
                        .any(|prefix| key.starts_with(prefix))
                }) {
                charge(&mut charged, row.value.len())?;
                Some(Arc::from(row.value))
            } else {
                None
            };
            sources.insert(
                row.key.to_vec(),
                Source {
                    shard: id,
                    deadline: row.deadline,
                    field_deadline: row.field_deadline,
                    legacy_raw,
                },
            );
            Ok(true)
        })?;
        if shards.is_empty() {
            return Ok(());
        }
        let mut deletes: Vec<_> = self
            .data
            .docs
            .iter()
            .filter(|(source, doc)| {
                (shards.contains(&doc.shard) && !seen.contains(*source))
                    || (shards.contains(&doc.source_shard) && !sources.contains_key(*source))
            })
            .map(|(source, _)| source.clone())
            .collect();
        deletes.extend(
            self.data
                .rejected
                .iter()
                .filter(|(source, doc)| {
                    (shards.contains(&doc.shard) && !seen.contains(*source))
                        || (shards.contains(&doc.source_shard) && !sources.contains_key(*source))
                })
                .map(|(source, _)| source.clone()),
        );
        // Source expirations can invalidate columns without changing the metadata
        // shard. Decode the same committed projection at the new command time.
        for (source, doc) in &self.data.docs {
            if sources.contains_key(source)
                && (doc.legacy || doc.field_deadline.is_some_and(|at| at < now))
            {
                changes.entry(source.clone()).or_insert_with(|| Pending {
                    shard: doc.shard,
                    source: source.clone(),
                    display: doc.name.clone(),
                    projection: Arc::clone(&doc.raw),
                    sequence: doc.order,
                    legacy: doc.legacy,
                });
            }
        }
        for (source, doc) in &self.data.rejected {
            if sources.contains_key(source)
                && (doc.legacy || doc.field_deadline.is_some_and(|at| at < now))
            {
                changes.entry(source.clone()).or_insert_with(|| Pending {
                    shard: doc.shard,
                    source: source.clone(),
                    display: doc.display.clone(),
                    projection: Arc::clone(&doc.raw),
                    sequence: doc.sequence,
                    legacy: doc.legacy,
                });
            }
        }
        let failed: BTreeSet<_> = self
            .data
            .docs
            .values()
            .filter(|doc| doc.load_failed.load(std::sync::atomic::Ordering::Relaxed))
            .map(|doc| doc.order)
            .collect();
        let result = (|| {
            for source in deletes {
                self.remove(&source)?;
                self.garbage.push(source);
            }
            let mut changes: Vec<_> = changes.into_values().collect();
            changes.sort_by(|a, b| a.sequence.cmp(&b.sequence).then(a.source.cmp(&b.source)));
            for change in changes {
                let old = self.data.docs.get(&change.source);
                let rejected = self.data.rejected.get(&change.source);
                let live = sources
                    .get(&change.source)
                    .map(|source| (source.shard, source.deadline, source.field_deadline))
                    .or_else(|| {
                        old.filter(|doc| !shards.contains(&doc.source_shard))
                            .map(|doc| (doc.source_shard, doc.deadline, doc.field_deadline))
                    })
                    .or_else(|| {
                        rejected
                            .filter(|doc| !shards.contains(&doc.source_shard))
                            .map(|doc| (doc.source_shard, doc.deadline, doc.field_deadline))
                    });
                let Some((source_shard, deadline, field_deadline)) = live else {
                    self.remove(&change.source)?;
                    self.garbage.push(change.source);
                    continue;
                };
                let raw = if change.legacy {
                    match sources
                        .get(&change.source)
                        .and_then(|source| source.legacy_raw.as_ref())
                    {
                        Some(raw) => Arc::from(projection::capture(
                            &self.schema,
                            &change.display,
                            raw,
                            now,
                            IndexingOptions::default(),
                        )?),
                        None => Arc::clone(&change.projection),
                    }
                } else {
                    Arc::clone(&change.projection)
                };
                if rejected.is_some_and(|old| {
                    old.sequence == change.sequence
                        && old.raw == raw
                        && old.field_deadline.is_none_or(|at| at >= now)
                }) {
                    continue;
                }
                if let Some(doc) = self.data.docs.get_mut(&change.source)
                    && doc.raw == raw
                    && doc.field_deadline.is_none_or(|at| at >= now)
                {
                    if doc.order != change.sequence
                        && let Some(sequences) = &mut self.data.sequences
                        && let Some(source) = sequences.remove(&doc.order)
                    {
                        sequences.insert(change.sequence, source);
                    }
                    doc.shard = change.shard;
                    doc.source_shard = source_shard;
                    doc.deadline = deadline;
                    doc.name = change.display;
                    doc.load_failed.store(
                        failed.contains(&change.sequence),
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    doc.order = change.sequence;
                    self.counters.max_id = self.counters.max_id.max(doc.order);
                    for graph in self.data.mutable_graphs.values_mut() {
                        graph.set_sequence(&change.source, change.sequence);
                    }
                    continue;
                }
                let started = Instant::now();
                let mut rejected = false;
                let parsed =
                    match self.parse_document(change.shard, &change.display, Arc::clone(&raw)) {
                        Ok((parsed, warnings)) => {
                            for warning in warnings {
                                self.counters.reject(&change.display, warning);
                            }
                            parsed
                        }
                        Err(error) if statistics::rejection(&error) => {
                            let error = *error
                                .into_inner()
                                .unwrap()
                                .downcast::<statistics::Rejection>()
                                .unwrap();
                            self.counters.reject(&change.display, error);
                            rejected = true;
                            None
                        }
                        Err(error) => return Err(error),
                    };
                self.remove(&change.source)?;
                if let Some(mut doc) = parsed {
                    charge(&mut self.data.bytes, doc.bytes)?;
                    doc.order = change.sequence;
                    self.counters.max_id = self.counters.max_id.max(doc.order);
                    doc.load_failed.store(
                        failed.contains(&change.sequence),
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    doc.source_shard = source_shard;
                    doc.deadline = deadline;
                    doc.legacy = change.legacy;
                    for (idx, vector) in &mut doc.vectors {
                        let FieldKind::Vector(v) = self.schema.fields[*idx].kind else {
                            unreachable!()
                        };
                        if v.algorithm != Algorithm::Flat {
                            self.data
                                .mutable_graphs
                                .entry(*idx)
                                .or_insert_with(|| {
                                    graph::Graph::new(v, self.schema.models.get(idx).cloned())
                                })
                                .add(&change.source, std::mem::take(vector), doc.order);
                        }
                    }
                    for (&i, values) in &doc.numbers {
                        for &n in values {
                            self.data
                                .numbers
                                .entry((i, selection::numeric_key(n)))
                                .or_default()
                                .insert(change.source.clone());
                        }
                    }
                    for (field, shape) in doc.shapes() {
                        self.data
                            .geometry
                            .entry(*field)
                            .or_default()
                            .insert(&change.source, shape);
                    }
                    for &field in doc.missing() {
                        self.data
                            .missing
                            .entry(field)
                            .or_default()
                            .insert(change.source.clone());
                    }
                    for term in &doc.terms {
                        self.data
                            .terms
                            .entry(term.clone())
                            .or_default()
                            .insert(change.source.clone());
                    }
                    for word in doc.frequencies.keys() {
                        use std::collections::btree_map::Entry;
                        match self.data.term_documents.entry(word.clone()) {
                            Entry::Vacant(entry) => {
                                charge(&mut self.data.bytes, 64 + word.len())?;
                                entry.insert(1);
                            }
                            Entry::Occupied(mut entry) => *entry.get_mut() += 1,
                        }
                    }
                    self.data.length += doc.length;
                    if let Some(sequences) = &mut self.data.sequences {
                        charge(&mut self.data.bytes, 64 + change.source.len())?;
                        sequences.insert(doc.order, change.source.clone());
                    }
                    self.data.docs.insert(change.source, doc);
                } else if rejected {
                    let doc = RejectedDocument {
                        shard: change.shard,
                        source_shard,
                        sequence: change.sequence,
                        display: change.display,
                        raw,
                        deadline,
                        field_deadline,
                        legacy: change.legacy,
                    };
                    charge(&mut self.data.bytes, doc.bytes())?;
                    self.data.rejected.insert(change.source, doc);
                }
                self.counters.indexing = self.counters.indexing.saturating_add(started.elapsed());
            }
            // Keep expiry observations fresh even when indexed values did not change.
            for (source, live) in sources {
                if let Some(doc) = self.data.docs.get_mut(&source) {
                    doc.source_shard = live.shard;
                    doc.deadline = live.deadline;
                }
                if let Some(doc) = self.data.rejected.get_mut(&source) {
                    doc.source_shard = live.shard;
                    doc.deadline = live.deadline;
                }
            }
            self.garbage.sort_unstable();
            self.garbage.dedup();
            Ok(())
        })();
        if result.is_err() {
            self.data = Data::default();
            return result;
        }
        for (&id, graph) in &self.data.mutable_graphs {
            if let Some(model) = graph.calibration()
                && self.schema.models.get(&id) != Some(model)
            {
                self.schema.models.insert(id, model.clone());
                self.calibration_dirty = true;
            }
        }
        self.data.stamps = stamps;
        Ok(())
    }

    fn remove(&mut self, name: &[u8]) -> io::Result<()> {
        if let Some(doc) = self.data.rejected.remove(name) {
            self.data.bytes -= doc.bytes();
        }
        if let Some(doc) = self.data.docs.remove(name) {
            self.data.bytes -= doc.bytes;
            if let Some(sequences) = &mut self.data.sequences
                && let Some(source) = sequences.remove(&doc.order)
            {
                self.data.bytes -= 64 + source.len();
            }
            self.data.length -= doc.length;
            for (field, shape) in doc.shapes() {
                if let std::collections::btree_map::Entry::Occupied(mut entry) =
                    self.data.geometry.entry(*field)
                {
                    entry.get_mut().remove(name, shape);
                    if entry.get().is_empty() {
                        entry.remove();
                    }
                }
            }
            for word in doc.frequencies.keys() {
                if let std::collections::btree_map::Entry::Occupied(mut entry) =
                    self.data.term_documents.entry(word.clone())
                {
                    *entry.get_mut() -= 1;
                    if *entry.get() == 0 {
                        self.data.bytes -= 64 + word.len();
                        entry.remove();
                    }
                }
            }
            for &field in doc.missing() {
                if let std::collections::btree_map::Entry::Occupied(mut entry) =
                    self.data.missing.entry(field)
                {
                    entry.get_mut().remove(name);
                    if entry.get().is_empty() {
                        entry.remove();
                    }
                }
            }
            for (i, values) in doc.numbers {
                for n in values {
                    if let std::collections::btree_map::Entry::Occupied(mut entry) =
                        self.data.numbers.entry((i, selection::numeric_key(n)))
                    {
                        entry.get_mut().remove(name);
                        if entry.get().is_empty() {
                            entry.remove();
                        }
                    }
                }
            }
            for term in doc.terms {
                if let std::collections::btree_map::Entry::Occupied(mut entry) =
                    self.data.terms.entry(term)
                {
                    entry.get_mut().remove(name);
                    if entry.get().is_empty() {
                        entry.remove();
                    }
                }
            }
            for id in doc.vectors.keys() {
                if let Some(graph) = self.data.mutable_graphs.get_mut(id) {
                    graph.remove(name);
                }
            }
        }
        Ok(())
    }

    pub fn words(&self) -> BTreeMap<&[u8], usize> {
        let mut words = BTreeMap::new();
        for ((i, term), rows) in &self.data.terms {
            if matches!(self.schema.fields[*i].kind, FieldKind::Text)
                && !term.starts_with(b"+")
                && !term.starts_with(b"~")
            {
                *words.entry(term.as_slice()).or_default() += rows.len();
            }
        }
        words
    }
    pub fn tags(&self, name: &[u8]) -> io::Result<Vec<&[u8]>> {
        let i = self
            .field(name)
            .map_err(|_| invalid("SEARCH_ATTR_BAD No such field"))?;
        if !matches!(self.schema.fields[i].kind, FieldKind::Tag(_)) {
            return Err(invalid("SEARCH_ATTR_BAD Not a tag field"));
        }
        Ok(self
            .data
            .terms
            .keys()
            .filter(|(field, _)| *field == i)
            .map(|(_, s)| s.as_slice())
            .collect())
    }
    fn field(&self, name: &[u8]) -> io::Result<usize> {
        self.schema
            .fields
            .iter()
            .position(|f| f.name == name)
            .ok_or_else(|| invalid("ERR Unknown field"))
    }

    /// Stable document identifier committed with the indexed source mutation.
    pub fn document_sequence(&self, name: &[u8]) -> Option<u64> {
        self.data.docs.get(name).map(|doc| doc.order)
    }

    /// Enable bounded resolution of suspended document IDs after key moves.
    pub fn enable_document_lookup(&mut self) -> io::Result<()> {
        if self.data.sequences.is_none() {
            let bytes = self
                .data
                .docs
                .keys()
                .try_fold(0usize, |total, name| total.checked_add(64 + name.len()))
                .ok_or_else(|| invalid("ERR search index exceeds memory budget"))?;
            charge(&mut self.data.bytes, bytes)?;
            self.data.sequences = Some(
                self.data
                    .docs
                    .iter()
                    .map(|(source, doc)| (doc.order, source.clone()))
                    .collect(),
            );
        }
        Ok(())
    }

    /// Reindexing retires the old ID; moving a key preserves its ID and name.
    pub fn document_by_sequence(&self, sequence: u64) -> Option<SearchMatch<'_>> {
        let source = self.data.sequences.as_ref()?.get(&sequence)?;
        let doc = self.data.docs.get(source)?;
        Some(SearchMatch {
            explanation: None,
            identity: source,
            sequence,
            failed: &doc.load_failed,
            score: 0.,
            docscore: doc.docscore(),
            payload: doc.payload(),
            name: &doc.name,
            distance: None,
            fields: &doc.fields,
            json_source: None,
            projection: Some(&doc.raw),
        })
    }

    pub fn query<'a>(
        &'a self,
        filter: &[u8],
        knn: Option<Knn<'_>>,
    ) -> io::Result<Vec<SearchMatch<'a>>> {
        self.query_with_dialect(filter, knn, 2)
    }

    pub fn query_with_dialect<'a>(
        &'a self,
        filter: &[u8],
        knn: Option<Knn<'_>>,
        dialect: u8,
    ) -> io::Result<Vec<SearchMatch<'a>>> {
        self.query_with_options(
            filter,
            knn,
            QueryOptions {
                dialect,
                min_prefix: 0,
                max_expansions: usize::MAX,
                ..QueryOptions::default()
            },
        )
    }

    pub fn query_with_options<'a>(
        &'a self,
        filter: &[u8],
        knn: Option<Knn<'_>>,
        options: QueryOptions,
    ) -> io::Result<Vec<SearchMatch<'a>>> {
        self.query_with_report(filter, knn, options)
            .map(|result| result.matches)
    }

    pub fn query_with_report<'a>(
        &'a self,
        filter: &[u8],
        knn: Option<Knn<'_>>,
        options: QueryOptions,
    ) -> io::Result<QueryResults<'a>> {
        self.query_with_filters(filter, knn, options, &[])
    }

    pub fn query_with_filters<'a>(
        &'a self,
        filter: &[u8],
        knn: Option<Knn<'_>>,
        options: QueryOptions,
        filters: &[QueryFilter<'_>],
    ) -> io::Result<QueryResults<'a>> {
        self.query_with_parameters(filter, knn, options, filters, None)
    }

    pub fn query_with_parameters<'a>(
        &'a self,
        filter: &[u8],
        knn: Option<Knn<'_>>,
        options: QueryOptions,
        filters: &[QueryFilter<'_>],
        parameters: Option<&QueryParameters<'_>>,
    ) -> io::Result<QueryResults<'a>> {
        self.observe_query(options.dialect);
        let plan = self.filter(filter, options, filters, parameters)?;
        // The wildcard in a pure vector query selects candidates, but is not
        // a text token. A real text filter retains its own scoring tree.
        let vector_only =
            knn.is_some() && matches!(plan.scoring.as_slice(), [selection::ScorePart::Virtual]);
        let include = |key: &[u8]| plan.hits.as_ref().is_none_or(|s| s.contains(key));
        let rank = |doc: &Document| {
            if !plan.rank_by_score && !options.scores_requested && !options.explain_scores {
                Ok((0., None))
            } else {
                self.score(
                    doc,
                    &plan.scoring,
                    options.scorer,
                    options.explain_scores,
                    vector_only,
                )
            }
        };
        let mut matches = Vec::new();
        if let Some(knn) = knn {
            let i = self.field(knn.field)?;
            let FieldKind::Vector(v) = self.schema.fields[i].kind else {
                return Err(invalid("ERR field is not a vector"));
            };
            let expected = v.dim * v.precision.width();
            if knn.blob.len() != expected {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "SEARCH_QUERY_BAD Error parsing vector similarity query: query vector blob size ({}) does not match index's expected size ({}).",
                        knn.blob.len(),
                        expected
                    ),
                ));
            }
            let q = v
                .precision
                .decode(knn.blob, v.dim)
                .ok_or_else(|| invalid("ERR invalid query vector blob size"))?;
            let mut scored = Vec::new();
            if let Some(graph) = self.data.mutable_graphs.get(&i) {
                let mut candidates = Vec::new();
                let size = graph.len();
                let mut limit = if knn.range.is_some() {
                    v.ef_search
                } else {
                    knn.count
                }
                .min(size);
                while limit > 0 {
                    options.check_deadline()?;
                    let window = knn.ef.unwrap_or(v.ef_search);
                    candidates = graph.nearest_with_deadline(&q, limit, window, options)?;
                    let outside = knn.range.is_some_and(|(radius, epsilon)| {
                        candidates
                            .last()
                            .is_some_and(|(_, d)| *d > radius + radius.abs() * epsilon)
                    });
                    candidates.retain(|(n, _)| include(n));
                    if limit == size
                        || outside
                        || (knn.range.is_none() && candidates.len() >= knn.count)
                    {
                        break;
                    }
                    limit = limit.saturating_mul(2).min(size);
                }
                scored.extend(candidates.into_iter().filter_map(|(name, distance)| {
                    let (name, document) = self.data.docs.get_key_value(&name)?;
                    knn.range
                        .is_none_or(|(radius, _)| distance <= radius)
                        .then_some((name, document, distance))
                }));
            } else if v.algorithm == Algorithm::Flat {
                let mut q = q;
                let mut query_normalization = None;
                for (ordinal, (name, document)) in self.data.docs.iter().enumerate() {
                    if ordinal & 255 == 0 {
                        options.check_deadline()?;
                    }
                    if !include(name) {
                        continue;
                    }
                    let Some(coordinates) = document.vectors.get(&i) else {
                        continue;
                    };
                    let mut rows = coordinates.chunks_exact(v.dim);
                    let mut distance = v.metric.distance_with_prepared_query(
                        v.precision,
                        &mut q,
                        rows.next().unwrap(),
                        &mut query_normalization,
                    );
                    for (index, row) in rows.enumerate() {
                        if index & 255 == 0 {
                            options.check_deadline()?;
                        }
                        let next = v.metric.distance_with_prepared_query(
                            v.precision,
                            &mut q,
                            row,
                            &mut query_normalization,
                        );
                        if next.total_cmp(&distance).is_lt() {
                            distance = next;
                        }
                    }
                    if knn.range.is_none_or(|(radius, _)| distance <= radius) {
                        scored.push((name, document, distance));
                    }
                }
            }
            let compare = |a: &(&Vec<u8>, &Document, f64), b: &(&Vec<u8>, &Document, f64)| {
                a.2.total_cmp(&b.2)
                    .then(a.1.order.cmp(&b.1.order))
                    .then(a.0.cmp(b.0))
            };
            // Each candidate already represents a document's best point. Only
            // the requested prefix needs ordering; keep the same complete tie
            // order when partitioning so the prefix equals a full sort.
            if knn.count < scored.len() {
                if knn.count != 0 {
                    scored.select_nth_unstable_by(knn.count, compare);
                }
                scored.truncate(knn.count);
            }
            scored.sort_unstable_by(compare);
            for (ordinal, (name, doc, distance)) in scored.into_iter().enumerate() {
                if ordinal & 255 == 0 {
                    options.check_deadline()?;
                }
                let (score, explanation) = rank(doc)?;
                matches.push(SearchMatch {
                    explanation,
                    score,
                    docscore: doc.docscore(),
                    payload: doc.payload(),
                    identity: name,
                    sequence: doc.order,
                    failed: &doc.load_failed,
                    name: &doc.name,
                    fields: &doc.fields,
                    json_source: None,
                    projection: Some(&doc.raw),
                    distance: Some(distance),
                });
            }
        } else {
            let mut docs = if let Some(names) = &plan.hits {
                names
                    .iter()
                    .filter_map(|name| self.data.docs.get_key_value(*name))
                    .collect::<Vec<_>>()
            } else {
                self.data.docs.iter().collect::<Vec<_>>()
            };
            docs.sort_unstable_by(|(ka, a), (kb, b)| a.order.cmp(&b.order).then(ka.cmp(kb)));
            for (ordinal, (name, doc)) in docs.into_iter().enumerate() {
                if ordinal & 255 == 0 {
                    options.check_deadline()?;
                }
                let (score, explanation) = rank(doc)?;
                matches.push(SearchMatch {
                    explanation,
                    score,
                    docscore: doc.docscore(),
                    payload: doc.payload(),
                    identity: name,
                    sequence: doc.order,
                    failed: &doc.load_failed,
                    name: &doc.name,
                    fields: &doc.fields,
                    json_source: None,
                    projection: Some(&doc.raw),
                    distance: None,
                });
            }
        }
        options.check_deadline()?;
        Ok(QueryResults {
            matches,
            prefix_expansions_limited: plan.prefix_expansions_limited,
            postings_read: plan.postings_read,
            rank_by_score: plan.rank_by_score,
            text_matches: options
                .collect_text_matches
                .then(|| TextMatches::new(plan.scoring, options.deadline)),
        })
    }
}
