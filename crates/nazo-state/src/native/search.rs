//! A secondary index over Redis hash or JSON documents.
mod embedded;
#[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
pub use super::ann::set_build_placement;
pub use embedded::Indexes;
pub mod expression;
mod geometry;
#[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
mod graph;
pub use geometry::Coordinates;
pub mod order;
mod positions;
mod projection;
mod schema;
pub use schema::{Filter, IndexOptions};
#[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
mod quantized;
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Calibration {
    Centered(Vec<f32>),
    Global(f32, f32),
}

mod scoring;
mod selection;
#[doc(hidden)]
pub use selection::pattern::spelling_matches;
mod statistics;
#[cfg(test)]
#[path = "../../tests/support/native/search.rs"]
mod test_support;
#[cfg(test)]
#[path = "../../tests/unit/native/search/token_origin_tests.rs"]
mod token_origin_tests;
#[cfg(all(test, target_pointer_width = "64", not(target_family = "wasm")))]
#[path = "../../tests/unit/native/search/vector_score_tests.rs"]
mod vector_score_tests;
#[cfg(all(test, target_pointer_width = "64", not(target_family = "wasm")))]
#[path = "../../tests/unit/native/search/vector_selection_tests.rs"]
mod vector_selection_tests;
pub use scoring::{ScoreExplanation, Scorer};
pub use statistics::{IndexErrors, IndexFailure, IndexStatistics};
mod presentation;
mod text;
use crate::time::Instant;
pub use presentation::{SummaryOptions, TextMatches, TextPresentation, TextSpan};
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
impl IndexingOptions {
    fn stem(self, field: &FieldOptions, language: &Language, word: &[u8]) -> Option<Vec<u8>> {
        if field.nostem || word.len() < self.min_stem as usize {
            return None;
        }
        text::stem(language, word)
    }
    fn phonetic(self, field: &FieldOptions, word: &[u8]) -> Option<Vec<u8>> {
        if !field.phonetic || word.len() < self.min_phonetic as usize {
            return None;
        }
        text::phonetic(word)
    }
    fn valid(self) -> bool {
        self.min_stem >= 2 && self.min_phonetic != 0
    }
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
    pub has_alias: bool,
    pub undefined_order: bool,
    pub phonetic: bool,
    pub index_empty: bool,
    pub index_missing: bool,
    pub sortable: bool,
    pub unnormalized: bool,
    pub nostem: bool,
    pub noindex: bool,
    pub case_sensitive: bool,
    pub weight: f64,
}
impl FieldOptions {
    fn projected(&self) -> bool {
        !self.noindex || self.sortable
    }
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
    pub options: IndexOptions,
    pub identity: Vec<u8>,
    /// A new identifier for each CREATE, retained by live schema edits.
    pub incarnation: u64,
    pub language: String,
    pub stopwords: Vec<Vec<u8>>,
    pub models: BTreeMap<usize, Calibration>,
    pub synonyms: Vec<(Vec<u8>, Vec<Vec<u8>>)>,
    pub source: DocumentKind,
    pub prefixes: Vec<Vec<u8>>,
    pub fields: Vec<Field>,
}

impl Schema {
    fn field(&self, name: &[u8]) -> Option<(usize, &Field)> {
        self.fields
            .iter()
            .enumerate()
            .find(|(_, field)| field.name == name)
    }

    /// Resolve a declared alias or use the supplied source name directly.
    pub fn resolve<'a>(&'a self, name: &'a [u8]) -> (&'a [u8], Option<&'a Field>) {
        match self.field(name) {
            Some((_, field)) => (&field.source, Some(field)),
            None => (name, None),
        }
    }

    fn dependencies(&self) -> impl Iterator<Item = &[u8]> {
        self.fields
            .iter()
            .filter(|f| f.options.projected())
            .map(|f| f.source.as_slice())
            .chain(self.metadata_dependencies())
    }
    fn metadata_dependencies(&self) -> impl Iterator<Item = &[u8]> {
        let opts = &self.options;
        opts.language_field
            .iter()
            .chain(opts.score_field.iter())
            .chain(opts.payload_field.iter())
            .chain(opts.filter.iter().flat_map(|f| f.properties()))
            .map(Vec::as_slice)
    }
    fn has_hash_metadata(&self) -> bool {
        self.source == DocumentKind::Hash && self.metadata_dependencies().next().is_some()
    }
    fn references(&self, name: &[u8]) -> bool {
        self.dependencies().any(|field| field == name)
    }
}

fn wall_millis() -> u64 {
    crate::time::SystemTime::now()
        .duration_since(crate::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}

impl DocumentKind {
    fn physical(raw: &[u8]) -> Option<Self> {
        match raw {
            [super::ESC, b'h' | b'H' | b'e' | b'E', ..] => Some(Self::Hash),
            [super::ESC, b'j', ..] => Some(Self::Json),
            _ => None,
        }
    }

    fn matches_live(self, raw: Option<&[u8]>, now_ms: u64) -> io::Result<bool> {
        let Some(raw) = raw else { return Ok(false) };
        Ok(Self::physical(raw) == Some(self) && super::hash_value_alive(raw, now_ms)?)
    }
}

#[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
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
}

impl Precision {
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
    fn blob_size(self) -> usize {
        self.dim * self.precision.width()
    }

    fn json_vectors(self, field: usize, values: &[Value]) -> io::Result<Vec<f64>> {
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

#[cfg(test)]
#[path = "../../tests/unit/native/search.rs"]
mod tests;

fn charge(used: &mut usize, amount: usize) -> io::Result<()> {
    *used = used
        .checked_add(amount)
        .ok_or_else(|| invalid("ERR search index exceeds memory budget"))?;
    Ok(())
}
// A graph-only posting needs identity, deadlines and a sequence. Keep the
// source fields and reverse postings together only on documents that use them.
#[derive(Default)]
struct DocumentMetadata {
    display: Option<Box<[u8]>>,
    length: usize,
    field_deadline: Option<u64>,
    score: f64,
    payload: Option<std::ops::Range<usize>>,
    missing: Vec<usize>,
    shapes: Vec<(usize, Arc<geometry::Shape>)>,
    frequencies: BTreeMap<Vec<u8>, usize>,
    raw: Option<Arc<[u8]>>,
    fields: Vec<(Vec<u8>, Vec<u8>)>,
    terms: Vec<(usize, Vec<u8>)>,
    numbers: BTreeMap<usize, smallvec::SmallVec<[f64; 1]>>,
}
struct Document {
    extras: Option<Box<DocumentMetadata>>,
    bytes: usize,
    shard: usize,
    source_shard: usize,
    load_failed: std::sync::atomic::AtomicBool,
    order: u64,
}
struct ParsedDocument {
    doc: Document,
    vectors: smallvec::SmallVec<[(usize, Arc<[f64]>); 1]>,
}
#[derive(Clone, Copy)]
enum TextToken {
    Original,
    Stem,
    Expansion,
}
impl DocumentMetadata {
    fn text_term(
        &mut self,
        doc: &mut Document,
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
        charge(&mut doc.bytes, 72 + word.len())?;
        *self.frequencies.entry(word.clone()).or_default() += frequency;
        self.terms.push((field, word));
        Ok(())
    }
}

impl Document {
    fn hit<'a>(
        &'a self,
        source: &'a [u8],
        sequence: u64,
        score: f64,
        distance: Option<f64>,
        explanation: Option<ScoreExplanation>,
    ) -> SearchMatch<'a> {
        SearchMatch {
            explanation,
            identity: source,
            sequence,
            failed: &self.load_failed,
            score,
            docscore: self.docscore(),
            payload: self.payload(),
            name: self.display(source),
            distance,
            fields: self.fields(),
            json_source: None,
            projection: self.raw().map(AsRef::as_ref),
        }
    }

    fn fields(&self) -> &[(Vec<u8>, Vec<u8>)] {
        self.extras.as_ref().map_or(&[], |x| &x.fields)
    }

    fn display<'a>(&'a self, source: &'a [u8]) -> &'a [u8] {
        self.extras
            .as_ref()
            .and_then(|x| x.display.as_deref())
            .unwrap_or_else(|| order::logical_key(source).unwrap_or(source))
    }

    fn length(&self) -> usize {
        self.extras.as_ref().map_or(0, |x| x.length)
    }

    fn field_deadline(&self) -> Option<u64> {
        self.extras.as_ref()?.field_deadline
    }

    fn raw(&self) -> Option<&Arc<[u8]>> {
        self.extras.as_ref()?.raw.as_ref()
    }

    fn same_projection(&self, raw: &[u8], sequence: u64, schema: &Schema) -> io::Result<bool> {
        let Some(stored) = self
            .extras
            .as_ref()
            .filter(|stored| stored.raw.is_some() || !stored.fields.is_empty())
        else {
            // External plain columns use their sequence as identity. Expiry
            // can add metadata (including rejection) without a new sequence.
            return Ok(self.order == sequence
                && (!schema.has_hash_metadata() || projection::metadata_slot(raw)?.1.is_empty()));
        };
        if let Some(previous) = &stored.raw {
            return Ok(previous.as_ref() == raw);
        }
        let (_, columns) = projection::decode(raw)?;
        Ok(columns.len() == stored.fields.len()
            && columns.iter().enumerate().all(|(i, column)| {
                column.index == i && column.expires.is_none() && column.value == stored.fields[i].1
            }))
    }

    fn docscore(&self) -> f64 {
        self.extras.as_ref().map_or(1., |extras| extras.score)
    }
    fn payload(&self) -> Option<&[u8]> {
        let range = self.extras.as_ref()?.payload.clone()?;
        Some(&self.raw()?[range])
    }
}

// Sequence is the natural result order. Keep the key as the final tie breaker.
type Posting = BTreeSet<(u64, Arc<[u8]>)>;

#[derive(Default)]
struct Data {
    length: usize,
    non_unit_scores: usize,
    // Physical keys are shared with graph nodes and, normally, the displayed key.
    docs: hashbrown::HashMap<Arc<[u8]>, Box<Document>, ahash::RandomState>,
    // Failed revisions are remembered like successful revisions: an unrelated
    // write in their shard must not reparse them or report another failure.
    rejected: BTreeMap<Vec<u8>, RejectedDocument>,
    // Cursors keep document IDs across key moves. Build this directory only
    // when a suspended pipeline needs to resolve those IDs again.
    sequences: Option<BTreeMap<u64, Arc<[u8]>>>,
    numbers: BTreeMap<(usize, u64), BTreeSet<Vec<u8>>>,
    geometry: BTreeMap<usize, geometry::Index>,
    terms: BTreeMap<(usize, Vec<u8>), Posting>,
    missing: BTreeMap<usize, BTreeSet<Vec<u8>>>,
    // One count per global TEXT term avoids rebuilding cross-field unions for
    // every BM25 leaf. Per-document frequencies already deduplicate fields.
    term_documents: BTreeMap<Vec<u8>, usize>,
    #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
    mutable_graphs: BTreeMap<usize, graph::Graph>,
    stamps: Vec<ShardStamp>,
    memory: IndexMemory,
}

// Follows the posting lists through schema replacement, failed refresh and DROP.
#[derive(Default)]
struct IndexMemory {
    bytes: usize,
    owner: Option<Arc<crate::byte_memory::Totals>>,
}

impl IndexMemory {
    fn belongs_to(&self, cache: &order::Cache) -> bool {
        self.owner
            .as_ref()
            .is_some_and(|owner| Arc::ptr_eq(owner, &cache.totals))
    }

    fn charge(&mut self, amount: usize) -> io::Result<()> {
        let mut next = self.bytes;
        charge(&mut next, amount)?;
        if self
            .owner
            .as_ref()
            .is_some_and(|store| !store.reserve_index(amount))
        {
            return Err(invalid("ERR search index exceeds memory budget"));
        }
        self.bytes = next;
        Ok(())
    }
    fn resize(&mut self, before: usize, after: usize) -> io::Result<()> {
        match after.cmp(&before) {
            std::cmp::Ordering::Greater => self.charge(after - before)?,
            std::cmp::Ordering::Less => self.release(before - after),
            std::cmp::Ordering::Equal => {}
        }
        Ok(())
    }
    fn release(&mut self, amount: usize) {
        self.bytes -= amount;
        if amount != 0
            && let Some(store) = &self.owner
        {
            store.resident_delta(amount.wrapping_neg());
        }
    }
}

impl Drop for IndexMemory {
    fn drop(&mut self) {
        self.release(self.bytes);
    }
}
struct RejectedDocument {
    shard: usize,
    source_shard: usize,
    sequence: u64,
    display: Vec<u8>,
    raw: Arc<[u8]>,
    field_deadline: Option<u64>,
}
impl RejectedDocument {
    fn bytes(&self) -> usize {
        128 + self.display.len() + self.raw.len()
    }
}

pub struct SearchIndex {
    external_content: bool,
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
    if DocumentKind::physical(raw) != Some(kind) {
        return Ok(false);
    }
    match kind {
        DocumentKind::Json => {
            json::body(raw)?;
            Ok(true)
        }
        DocumentKind::Hash => {
            // Counting an off-page hit needs no owned fields. The same visitor
            // validates the encoding and excludes expired hash fields.
            super::visit_hash_fields(raw, now, |_, _, _| Ok(())).map(|count| count != 0)
        }
    }
}

fn current_json_values(raw: &[u8], source: &[u8]) -> io::Result<Option<Vec<u8>>> {
    if !source.starts_with(b"$") {
        return Ok(None);
    }
    json::project_fields(raw, &DocumentPath::parse(source)?)
}

fn current_json_expression(
    raw: &[u8],
    source: &[u8],
    dialect: u8,
) -> io::Result<Option<expression::Value<'static>>> {
    let Some(encoded) = current_json_values(raw, source)? else {
        return Ok(None);
    };
    let values = projection::json_values(&encoded)?;
    json_expression(&values, Some(encoded), false, dialect)
}

/// Load one current field without copying the rest of the source document.
pub fn document_field(
    schema: &Schema,
    raw: &[u8],
    now: u64,
    name: &[u8],
    dialect: u8,
) -> io::Result<Option<expression::Value<'static>>> {
    if DocumentKind::physical(raw) != Some(schema.source) {
        return Ok(None);
    }
    let (source, field) = schema.resolve(name);
    match schema.source {
        DocumentKind::Json => current_json_expression(raw, source, dialect),
        DocumentKind::Hash => {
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
    }
}

/// Decode current document content for RETURN/LOAD, independently of index facts.
pub fn document_fields(
    kind: DocumentKind,
    raw: &[u8],
    now: u64,
) -> io::Result<Option<DocumentFields>> {
    document_fields_where(kind, raw, now, |_| true)
}

/// Copy only selected hash fields. An empty projection of a live document
/// remains distinguishable from a missing or fully expired document.
pub fn document_fields_where(
    kind: DocumentKind,
    raw: &[u8],
    now: u64,
    keep: impl Fn(&[u8]) -> bool,
) -> io::Result<Option<DocumentFields>> {
    if DocumentKind::physical(raw) != Some(kind) {
        return Ok(None);
    }
    match kind {
        DocumentKind::Json => {
            json::body(raw)?;
            Ok(Some(DocumentFields::Json(raw.to_vec())))
        }
        DocumentKind::Hash => {
            let mut fields = Vec::new();
            let live = super::visit_hash_fields(raw, now, |name, value, _| {
                if keep(name) {
                    fields.push((name.to_vec(), value.to_vec()));
                }
                Ok(())
            })?;
            Ok((live != 0).then_some(DocumentFields::Hash(fields)))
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
    /// Non-sortable HASH vectors can be fetched by their physical key
    /// instead of retaining a second copy for aggregation.
    pub fn needs_content(&self) -> bool {
        self.fields.is_empty() && self.projection.is_none() && self.json_source.is_none()
    }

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
        if self.projection.is_some() && schema.source == DocumentKind::Json {
            return Ok(self
                .projected_values(schema, name)?
                .and_then(|values| values.into_iter().next().map(search_value)));
        }
        let (source, _) = schema.resolve(name);
        self.current_value(schema.source, source)
    }

    fn current_value(
        &self,
        kind: DocumentKind,
        source: &[u8],
    ) -> io::Result<Option<SearchValue<'_>>> {
        use std::borrow::Cow;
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
        if let Some((_, v)) = self.fields.iter().find(|(k, _)| k == source) {
            return Ok(Some(SearchValue::Bytes(Cow::Borrowed(v))));
        }
        if kind != DocumentKind::Json || !source.starts_with(b"$") {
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
        projection::column_value(raw, field)?
            .map(projection::json_values)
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
        let (source, field) =
            if schema.source == DocumentKind::Json && self.json_source.is_none() && !retained {
                (name, None)
            } else {
                schema.resolve(name)
            };
        let sortable = field.filter(|field| retained && field.options.sortable);
        if sortable.is_some_and(|field| matches!(field.kind, FieldKind::GeoShape(_))) {
            return Ok(None);
        }
        if schema.source != DocumentKind::Json {
            let numeric = field.is_some_and(|field| matches!(field.kind, FieldKind::Numeric));
            return self
                .current_value(schema.source, source)?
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
        if let Some(raw) = self.json_source {
            return current_json_expression(raw, source, dialect);
        }
        let Some(values) = self.projected_values(schema, name)? else {
            return Ok(None);
        };
        json_expression(&values, None, sortable.is_some(), dialect)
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
        if let Some(raw) = self.json_source {
            let (source, _) = schema.resolve(name);
            return current_json_values(raw, source)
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
        if self.projection.is_some() && schema.source == DocumentKind::Json {
            let Some(values) = self.projected_values(schema, name)? else {
                return Ok(None);
            };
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
        let (source, field) = schema.resolve(name);
        let value = self.current_value(schema.source, source)?;
        if field.is_some_and(|field| matches!(field.kind, FieldKind::Numeric)) {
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
fn validate_sortable_array(values: &[Value], field: &Field, i: usize) -> io::Result<()> {
    if values.is_empty() && field.options.sortable {
        return Err(statistics::rejected(
            i,
            "SEARCH_GENERIC Failed to get value from iterator",
        ));
    }
    Ok(())
}

fn append_numeric_values(
    strings: &mut Vec<Vec<u8>>,
    mut values: Vec<Value>,
    field: &Field,
    i: usize,
) -> io::Result<()> {
    // A direct array and a multi-match path both index every
    // number. Nulls are skipped; a non-numeric member rejects
    // the complete document, never just that array element.
    let (values, multi_value) = match values.as_mut_slice() {
        [Value::Array(items)] => {
            validate_sortable_array(items, field, i)?;
            (std::mem::take(items), true)
        }
        _ => {
            let multi_match = values.len() > 1;
            (values, multi_match)
        }
    };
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
    Ok(())
}

fn append_text_value(
    strings: &mut Vec<Vec<u8>>,
    value: Value,
    field: &Field,
    i: usize,
    multi_value: bool,
) -> io::Result<()> {
    match value {
        Value::String(s) => strings.push(s.into_bytes()),
        Value::Bool(value) if !multi_value && matches!(field.kind, FieldKind::Tag(_)) => {
            strings.push(value.to_string().into_bytes());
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
    Ok(())
}

impl SearchIndex {
    fn word(&self, language: Language, raw: &[u8]) -> Option<Vec<u8>> {
        let word = text::lowercase(raw);
        // Chinese keeps stopwords when indexing, irrespective of query admission.
        (language == Language::Chinese || !self.stopwords.contains(&word)).then_some(word)
    }
    /// Keep document and graph state when extending the same live schema.
    /// Existing field definitions and calibration must remain identical. This
    /// preserves loader failures for document IDs that were not reindexed.
    pub fn retain_documents(&mut self, mut previous: Self) {
        if self.schema.identity == previous.schema.identity
            && self.schema.incarnation == previous.schema.incarnation
        {
            self.counters = std::mem::take(&mut previous.counters);
        }
        if self.external_content == previous.external_content
            && self.schema.identity == previous.schema.identity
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

    /// For callers that fetch result content from the source HASH. A plain
    /// non-sortable vector needs coordinates for scoring, but no stored reply
    /// bytes. The standalone index keeps returning borrowed fields as before.
    pub fn with_content_loader(schema: Schema) -> io::Result<Self> {
        let mut index = Self::new(schema)?;
        index.external_content = index.schema.source == DocumentKind::Hash
            && index
                .schema
                .fields
                .iter()
                .any(|f| matches!(f.kind, FieldKind::Vector(_)))
            && index.schema.fields.iter().all(|f| {
                !f.options.sortable
                    && !f.options.noindex
                    && matches!(f.kind, FieldKind::Vector(_) | FieldKind::Tag(_))
            });
        Ok(index)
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
            // Non-vector builds can decode the catalog but cannot serve vector fields.
            #[cfg(any(target_pointer_width = "32", target_family = "wasm"))]
            if matches!(field.kind, FieldKind::Vector(_)) {
                return Err(io::ErrorKind::Unsupported.into());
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
            external_content: false,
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
        source: &[u8],
        name: &[u8],
        raw: Arc<[u8]>,
        now: u64,
    ) -> io::Result<(Option<ParsedDocument>, Vec<statistics::Rejection>)> {
        if raw.len() > projection::MAX_BYTES {
            return Err(invalid("ERR document exceeds search index limit"));
        }
        let mut doc = Document {
            extras: None,
            bytes: size_of::<Document>() + raw.len() * 2 + source.len() + 2 * size_of::<usize>(),
            shard,
            source_shard: shard,
            load_failed: std::sync::atomic::AtomicBool::new(false),
            order: 0,
        };

        let (indexing, columns) = projection::decode(&raw)?;

        // Full positional correspondence makes byte-for-byte comparison
        // possible without retaining the second copy of a HASH vector.
        let plain = self.schema.source == DocumentKind::Hash
            && columns.len() == self.schema.fields.len()
            && columns.iter().enumerate().all(|(i, c)| {
                c.index == i
                    && c.expires.is_none()
                    && !matches!(self.schema.fields[i].kind, FieldKind::Text)
            });
        let load_vector = self.external_content && plain;
        let metadata = projection::document_metadata(&columns)?;
        if metadata.as_ref().is_some_and(|metadata| !metadata.admitted) {
            return Ok((None, Vec::new()));
        }
        let document_stemmer = projection::language(metadata.as_ref(), self.stemmer)?;
        let mut warnings = Vec::new();
        let mut extras = DocumentMetadata {
            display: (order::logical_key(source).unwrap_or(source) != name)
                .then(|| Box::from(name)),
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
            ..Default::default()
        };
        let mut vectors = smallvec::SmallVec::new();
        if !load_vector {
            extras
                .fields
                .reserve_exact(columns.len().min(self.schema.fields.len()));
        }
        for column in &columns {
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
                    // Synonym groups belong to the captured field, including
                    // its deadline. Ignore expansions whose source has expired.
                    if columns
                        .binary_search_by_key(&field, |c| c.index)
                        .is_ok_and(|i| columns[i].expires.is_some_and(|at| at < now))
                    {
                        continue;
                    }
                    let term = [b"~".as_slice(), group.as_slice()].concat();
                    charge(&mut doc.bytes, count.saturating_mul(term.len() + 64))?;
                    for _ in 0..count {
                        extras.text_term(
                            &mut doc,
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
            extras.field_deadline = extras
                .field_deadline
                .into_iter()
                .chain(column.expires)
                .min();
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
                extras.fields.push((field.source.clone(), display));
                if field.options.noindex {
                    continue;
                }
                if let FieldKind::Vector(v) = field.kind {
                    let coordinates = v.json_vectors(i, &values)?;
                    if !coordinates.is_empty() {
                        vectors.push((i, coordinates.into()));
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
                    append_numeric_values(&mut strings, values, field, i)?;
                } else {
                    let multi_match = values.len() > 1;
                    for value in values {
                        if let Value::Array(values) = value {
                            validate_sortable_array(&values, field, i)?;
                            for value in values {
                                append_text_value(&mut strings, value, field, i, true)?;
                            }
                        } else {
                            append_text_value(&mut strings, value, field, i, multi_match)?;
                        }
                    }
                }
            } else {
                if !load_vector && !extras.fields.iter().any(|(name, _)| *name == field.source) {
                    extras
                        .fields
                        .push((field.source.clone(), column.value.to_vec()));
                }
                if field.options.noindex {
                    continue;
                }
                if let FieldKind::Vector(v) = field.kind {
                    let Some(vector) = v.precision.decode(column.value, v.dim) else {
                        return Err(statistics::rejected(
                            i,
                            format!(
                                "SEARCH_VECTOR_BLOB_SIZE_MISMATCH Could not add vector with blob size {} (expected size {})",
                                column.value.len(),
                                v.blob_size()
                            ),
                        ));
                    };
                    vectors.push((i, vector.into()));
                    continue;
                }
                strings.push(column.value.to_vec());
            }
            for value in strings {
                match field.kind {
                    FieldKind::Text => {
                        if value.is_empty() && field.options.index_empty {
                            charge(&mut doc.bytes, 128 + name.len())?;
                            extras.text_term(
                                &mut doc,
                                i,
                                Vec::new(),
                                field.options.weight,
                                TextToken::Original,
                            )?;
                        }
                        for token in text::tokens_for(document_stemmer, &value) {
                            charge(&mut doc.bytes, 128 + name.len() + token.len() * 2)?;
                            let Some(term) = self.word(document_stemmer, &token) else {
                                continue;
                            };
                            if let Some(phonetic) = indexing.phonetic(&field.options, &term) {
                                charge(&mut doc.bytes, 128 + name.len() + phonetic.len() * 2)?;
                                extras.text_term(
                                    &mut doc,
                                    i,
                                    phonetic,
                                    field.options.weight,
                                    TextToken::Expansion,
                                )?;
                            }
                            if let Some(stem) =
                                indexing.stem(&field.options, &document_stemmer, &term)
                                && stem[1..] != term
                            {
                                charge(&mut doc.bytes, 128 + name.len() + stem.len() * 2)?;
                                extras.text_term(
                                    &mut doc,
                                    i,
                                    stem,
                                    field.options.weight,
                                    TextToken::Stem,
                                )?;
                            }
                            extras.text_term(
                                &mut doc,
                                i,
                                term,
                                field.options.weight,
                                TextToken::Original,
                            )?;
                        }
                    }
                    FieldKind::Tag(sep) => {
                        for tag in value
                            .split(|&c| sep != 0 && c == sep)
                            .map(|tag| if sep == 0 { tag } else { tag.trim_ascii() })
                            .filter(|s| !s.is_empty() || field.options.index_empty)
                        {
                            charge(&mut doc.bytes, 136 + tag.len() * 2)?;
                            extras.terms.push((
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
                        extras.numbers.entry(i).or_default().push(n);
                    }
                    FieldKind::Geo => {
                        let point = search_geo_point(&value, i)?;
                        charge(&mut doc.bytes, 128 + name.len())?;
                        extras.numbers.entry(i).or_default().push(point.score());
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
            extras.numbers.retain(|&field, _| field < failure.field);
            vectors.retain(|(field, _)| *field < failure.field);
            extras.terms.retain(|(field, _)| {
                *field < failure.field || matches!(self.schema.fields[*field].kind, FieldKind::Text)
            });
        }
        for values in extras.numbers.values_mut() {
            values.sort_unstable_by(f64::total_cmp);
            values.dedup_by(|left, right| *left == *right);
        }
        if load_vector {
            doc.bytes -= raw.len() * 2;
        } else if plain && extras.fields.len() == self.schema.fields.len() {
            doc.bytes -= raw.len();
        } else {
            extras.raw = Some(raw);
        }
        extras.terms.sort_unstable();
        extras.terms.dedup();
        if !load_vector
            || !extras.terms.is_empty()
            || extras.display.is_some()
            || (extras.score as f32).to_bits() != 1f32.to_bits()
            || extras.payload.is_some()
            || !extras.missing.is_empty()
            || !extras.shapes.is_empty()
        {
            charge(
                &mut doc.bytes,
                std::mem::size_of::<DocumentMetadata>()
                    + extras.display.as_deref().map_or(0, <[u8]>::len)
                    + extras.missing.capacity() * std::mem::size_of::<usize>()
                    + extras.shapes.capacity()
                        * std::mem::size_of::<(usize, Arc<geometry::Shape>)>()
                    + extras.missing.len() * (128 + name.len()),
            )?;
            doc.extras = Some(Box::new(extras));
        }
        Ok((Some(ParsedDocument { doc, vectors }), warnings))
    }

    /// Refresh from an atomic source snapshot. Cross-shard comparisons, decoding,
    /// graph edits and tokenization run after the storage guards are released.
    pub fn refresh(
        &mut self,
        snapshot: impl FnOnce(&[ShardStamp], &mut ShardVisit<'_>) -> io::Result<Vec<ShardStamp>>,
    ) -> io::Result<()> {
        self.refresh_in(None, snapshot)
    }

    /// A read can share the current index until its store, source revisions
    /// or earliest source deadline changes. Staged snapshots never qualify.
    pub fn is_current(&self, cache: &order::Cache) -> bool {
        !self.calibration_dirty
            && self.garbage.is_empty()
            && self.data.memory.belongs_to(cache)
            && cache.current(&self.data.stamps)
    }

    /// Bind derived data to its source store, including on lazy rebuilds.
    pub fn refresh_in(
        &mut self,
        cache: Option<&order::Cache>,
        snapshot: impl FnOnce(&[ShardStamp], &mut ShardVisit<'_>) -> io::Result<Vec<ShardStamp>>,
    ) -> io::Result<()> {
        self.refresh_at(cache, wall_millis(), snapshot)
    }

    /// Refresh at the observation time (Unix milliseconds) of the source snapshot.
    /// A staged command must keep this fixed even when a query runs for a long time.
    pub fn refresh_at(
        &mut self,
        cache: Option<&order::Cache>,
        now: u64,
        snapshot: impl FnOnce(&[ShardStamp], &mut ShardVisit<'_>) -> io::Result<Vec<ShardStamp>>,
    ) -> io::Result<()> {
        if let Some(cache) = cache
            && !self.data.memory.belongs_to(cache)
        {
            self.data = Data::default();
            self.data.memory.owner = Some(cache.totals.clone());
        }
        enum Projection {
            Cached(Arc<[u8]>),
            Owned(Arc<[u8]>),
            Batch(std::ops::Range<usize>),
        }
        struct Pending {
            shard: usize,
            display: Option<Box<[u8]>>,
            projection: Projection,
            sequence: u64,
        }
        // The source and its posting may arrive in either order and from different shards.
        #[derive(Default)]
        struct Capture {
            live: Option<(usize, Option<u64>)>,
            posting: Option<Pending>,
        }
        let mut rows = hashbrown::HashMap::<Vec<u8>, Capture, ahash::RandomState>::default();
        let mut shards = BTreeSet::new();
        // Shards arrive out of order, but we apply postings in sequence order.
        // Release each group of projections as its coordinates enter the index.
        const GROUP: u64 = 32 * 1024;
        let bulk = self.external_content && self.data.docs.is_empty();
        let mut batches = BTreeMap::<u64, Vec<u8>>::new();
        let mut scratch = IndexMemory {
            owner: self.data.memory.owner.clone(),
            bytes: 0,
        };
        let stamps = snapshot(&self.data.stamps, &mut |id, row| {
            let Some(row) = row else {
                shards.insert(id);
                return Ok(false);
            };
            if order::visit(row.key, row.value, &self.schema.identity, |record| {
                let projection = if bulk {
                    let batch = batches.entry(record.sequence / GROUP).or_default();
                    let start = batch.len();
                    let need = start + record.projection.len();
                    if need > batch.capacity() {
                        // Concurrent growth across many groups can leave all old
                        // allocations resident until long after the refresh.
                        let capacity = (batch.capacity() * 2).max(need);
                        scratch.charge(capacity)?;
                        let mut next = Vec::with_capacity(capacity);
                        next.extend_from_slice(batch);
                        scratch.release(batch.capacity());
                        crate::ByteStore::discard_vec_pages(std::mem::replace(batch, next));
                    }
                    batch.extend_from_slice(record.projection);
                    Projection::Batch(start..batch.len())
                } else {
                    scratch.charge(record.projection.len())?;
                    Projection::Owned(Arc::from(record.projection))
                };
                rows.entry_ref(record.source).or_default().posting = Some(Pending {
                    shard: id,
                    display: (order::logical_key(record.source) != Some(record.display))
                        .then(|| record.display.into()),
                    projection,
                    sequence: record.sequence,
                });
                Ok(())
            })? {
                // Metadata may depend on a timed HASH field absent from the
                // public schema. Refresh this posting along with its source.
                return Ok(row.field_deadline.is_some());
            }
            if order::logical_key(row.key).is_none() {
                return Ok(false);
            }
            if !self.schema.source.matches_live(Some(row.value), now)? {
                return Ok(false);
            }
            scratch.charge(row.key.len() + 64)?;
            rows.entry_ref(row.key).or_default().live = Some((id, row.field_deadline));
            Ok(true)
        })?;
        if shards.is_empty() {
            return Ok(());
        }
        let mut deletes = Vec::new();
        // Re-evaluate expired columns even when only the source shard changed.
        let mut observe = |row: Option<&Capture>,
                           source: &[u8],
                           shard: usize,
                           source_shard: usize,
                           deadline: Option<u64>| {
            if (shards.contains(&shard) && row.as_ref().is_none_or(|r| r.posting.is_none()))
                || (shards.contains(&source_shard) && row.as_ref().is_none_or(|r| r.live.is_none()))
            {
                deletes.push(source.to_vec());
                return false;
            }
            deadline.is_some_and(|at| at < now)
                && row.is_some_and(|r| r.live.is_some() && r.posting.is_none())
        };
        for (source, doc) in &self.data.docs {
            if observe(
                rows.get(source.as_ref() as &[u8]),
                source,
                doc.shard,
                doc.source_shard,
                doc.field_deadline(),
            ) {
                rows.get_mut(source.as_ref()).unwrap().posting = Some(Pending {
                    shard: doc.shard,
                    display: Some(doc.display(source).into()),
                    projection: Projection::Cached(Arc::clone(doc.raw().unwrap())),
                    sequence: doc.order,
                });
            }
        }
        for (source, doc) in &self.data.rejected {
            if observe(
                rows.get(source.as_ref() as &[u8]),
                source,
                doc.shard,
                doc.source_shard,
                doc.field_deadline,
            ) {
                rows.get_mut(source).unwrap().posting = Some(Pending {
                    shard: doc.shard,
                    display: Some(doc.display.as_slice().into()),
                    projection: Projection::Cached(Arc::clone(&doc.raw)),
                    sequence: doc.sequence,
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
            let mut changes = Vec::new();
            if bulk {
                changes.reserve_exact(rows.values().filter(|r| r.posting.is_some()).count());
            }
            for (source, row) in rows {
                if let Some(posting) = row.posting {
                    changes.push((source, posting, row.live));
                } else if let Some((shard, _)) = row.live {
                    if let Some(doc) = self.data.docs.get_mut(source.as_slice()) {
                        doc.source_shard = shard;
                    }
                    if let Some(doc) = self.data.rejected.get_mut(&source) {
                        doc.source_shard = shard;
                    }
                }
            }
            changes.sort_unstable_by(|(ka, a, _), (kb, b, _)| {
                a.sequence.cmp(&b.sequence).then(ka.cmp(kb))
            });
            // Pack equal TAG values into the same FLAT tiles on initial load.
            // Keep the staging groups bounded and preserve document sequence
            // for ranking. DiskANN insertion order must not change.
            if bulk
                && self.schema.fields.iter().any(
                    |f| matches!(f.kind, FieldKind::Vector(v) if v.precision != Precision::Float64),
                )
                && !self.schema.fields.iter().any(
                    |f| matches!(f.kind, FieldKind::Vector(v) if v.algorithm != Algorithm::Flat),
                )
                && let Some(tag) = self
                    .schema
                    .fields
                    .iter()
                    .position(|f| matches!(f.kind, FieldKind::Tag(_)) && !f.options.noindex)
            {
                for group in
                    changes.chunk_by_mut(|a, b| a.1.sequence / GROUP == b.1.sequence / GROUP)
                {
                    let batch = &batches[&(group[0].1.sequence / GROUP)];
                    let bytes = group.len() * size_of::<(&[u8], usize)>();
                    scratch.charge(bytes)?;
                    group.sort_by_cached_key(|(_, change, _)| {
                        let Projection::Batch(range) = &change.projection else {
                            unreachable!()
                        };
                        projection::column_value(&batch[range.clone()], tag)
                            .ok()
                            .flatten()
                    });
                    scratch.release(bytes);
                }
            }
            // Collect only DiskANN slot numbers, never a second vector buffer.
            #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
            let mut links =
                (changes.len() >= 8192).then(|| vec![Vec::new(); self.schema.fields.len()]);
            let mut batch = Vec::new();
            let mut group = None;
            for (source, change, live) in changes {
                if let Projection::Owned(raw) = &change.projection {
                    scratch.release(raw.len());
                }
                let old = self.data.docs.get(source.as_slice());
                let rejected = self.data.rejected.get(&source);
                let live = live
                    .or_else(|| {
                        old.filter(|doc| !shards.contains(&doc.source_shard))
                            .map(|doc| (doc.source_shard, doc.field_deadline()))
                    })
                    .or_else(|| {
                        rejected
                            .filter(|doc| !shards.contains(&doc.source_shard))
                            .map(|doc| (doc.source_shard, doc.field_deadline))
                    });
                let Some((source_shard, field_deadline)) = live else {
                    self.remove(&source)?;
                    self.garbage.push(source);
                    continue;
                };
                let display = change
                    .display
                    .as_deref()
                    .unwrap_or_else(|| order::logical_key(&source).unwrap_or(&source));
                let raw = match change.projection {
                    Projection::Owned(raw) | Projection::Cached(raw) => raw,
                    Projection::Batch(range) => {
                        let id = change.sequence / GROUP;
                        if group != Some(id) {
                            scratch.release(batch.capacity());
                            crate::ByteStore::discard_vec_pages(batch);
                            batch = batches.remove(&id).unwrap();
                            group = Some(id);
                        }
                        Arc::from(&batch[range])
                    }
                };
                if rejected.is_some_and(|old| {
                    old.sequence == change.sequence
                        && old.raw == raw
                        && old.field_deadline.is_none_or(|at| at >= now)
                }) {
                    continue;
                }
                if let Some((identity, doc)) = self.data.docs.get_key_value_mut(source.as_slice())
                    && doc.display(&source) == display
                    && doc.same_projection(&raw, change.sequence, &self.schema)?
                    && doc.field_deadline().is_none_or(|at| at >= now)
                {
                    if doc.order != change.sequence
                        && let Some(sequences) = &mut self.data.sequences
                        && let Some(source) = sequences.remove(&doc.order)
                    {
                        sequences.insert(change.sequence, source);
                    }
                    doc.shard = change.shard;
                    doc.source_shard = source_shard;
                    doc.load_failed.store(
                        failed.contains(&change.sequence),
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    if doc.order != change.sequence {
                        if let Some(extras) = &doc.extras {
                            for term in &extras.terms {
                                let posting = self.data.terms.get_mut(term).unwrap();
                                posting.remove(&(doc.order, identity.clone()));
                                posting.insert((change.sequence, identity.clone()));
                            }
                        }
                        doc.order = change.sequence;
                        self.counters.max_id = self.counters.max_id.max(doc.order);
                        #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
                        for graph in self.data.mutable_graphs.values_mut() {
                            graph.set_sequence(&source, change.sequence);
                        }
                    }
                    continue;
                }
                let started = Instant::now();
                let mut rejected = false;
                let parsed = match self.parse_document(
                    change.shard,
                    &source,
                    display,
                    Arc::clone(&raw),
                    now,
                ) {
                    Ok((parsed, warnings)) => {
                        for warning in warnings {
                            self.counters.reject(display, warning);
                        }
                        parsed
                    }
                    Err(error) if statistics::rejection(&error) => {
                        let error = *error
                            .into_inner()
                            .unwrap()
                            .downcast::<statistics::Rejection>()
                            .unwrap();
                        self.counters.reject(display, error);
                        rejected = true;
                        None
                    }
                    Err(error) => return Err(error),
                };
                self.remove(&source)?;
                if let Some(ParsedDocument { mut doc, vectors }) = parsed {
                    #[cfg(any(target_pointer_width = "32", target_family = "wasm"))]
                    debug_assert!(vectors.is_empty());
                    self.data.memory.charge(doc.bytes)?;
                    doc.order = change.sequence;
                    self.counters.max_id = self.counters.max_id.max(doc.order);
                    doc.load_failed.store(
                        failed.contains(&change.sequence),
                        std::sync::atomic::Ordering::Relaxed,
                    );
                    doc.source_shard = source_shard;
                    let identity: Arc<[u8]> = Arc::from(source.as_slice());
                    #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
                    for (idx, vector) in vectors {
                        let FieldKind::Vector(v) = self.schema.fields[idx].kind else {
                            unreachable!()
                        };
                        let graph = self.data.mutable_graphs.entry(idx).or_insert_with(|| {
                            graph::Graph::new(v, self.schema.models.get(&idx).cloned())
                        });
                        let before = graph.storage_bytes();
                        let mut slots = links.as_mut().map(|all| &mut all[idx]);
                        let reserved = slots.as_ref().map_or(0, |s| s.capacity());
                        graph.add_document(&identity, vector, doc.order, slots.as_deref_mut())?;
                        if let Some(slots) = slots
                            && slots.capacity() != reserved
                        {
                            scratch.charge((slots.capacity() - reserved) * size_of::<u32>())?;
                        }
                        self.data.memory.resize(before, graph.storage_bytes())?;
                    }
                    if let Some(extras) = &doc.extras {
                        for (&i, values) in &extras.numbers {
                            for &n in values {
                                self.data
                                    .numbers
                                    .entry((i, selection::numeric_key(n)))
                                    .or_default()
                                    .insert(source.clone());
                            }
                        }
                        for (field, shape) in &extras.shapes {
                            self.data
                                .geometry
                                .entry(*field)
                                .or_default()
                                .insert(&source, shape);
                        }
                        for &field in &extras.missing {
                            self.data
                                .missing
                                .entry(field)
                                .or_default()
                                .insert(source.clone());
                        }
                        for term in &extras.terms {
                            self.data
                                .terms
                                .entry(term.clone())
                                .or_default()
                                .insert((doc.order, identity.clone()));
                        }
                        for word in extras.frequencies.keys() {
                            use std::collections::btree_map::Entry;
                            match self.data.term_documents.entry(word.clone()) {
                                Entry::Vacant(entry) => {
                                    self.data.memory.charge(64 + word.len())?;
                                    entry.insert(1);
                                }
                                Entry::Occupied(mut entry) => *entry.get_mut() += 1,
                            }
                        }
                    }
                    self.data.length += doc.length();
                    self.data.non_unit_scores += usize::from(doc.docscore() != 1.);
                    if let Some(sequences) = &mut self.data.sequences {
                        self.data.memory.charge(64)?;
                        sequences.insert(doc.order, Arc::clone(&identity));
                    }
                    let before = self.data.docs.allocation_size();
                    self.data.docs.insert(identity, Box::new(doc));
                    self.data
                        .memory
                        .resize(before, self.data.docs.allocation_size())?;
                } else if rejected {
                    let doc = RejectedDocument {
                        shard: change.shard,
                        source_shard,
                        sequence: change.sequence,
                        display: display.to_vec(),
                        raw,
                        field_deadline,
                    };
                    self.data.memory.charge(doc.bytes())?;
                    self.data.rejected.insert(source, doc);
                }
                self.counters.indexing = self.counters.indexing.saturating_add(started.elapsed());
            }
            scratch.release(batch.capacity());
            crate::ByteStore::discard_vec_pages(batch);
            drop(batches);
            if self.data.docs.is_empty() {
                self.data.memory.release(self.data.docs.allocation_size());
                self.data.docs = Default::default();
            }
            #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
            if let Some(links) = links {
                for (&id, graph) in &self.data.mutable_graphs {
                    graph.link_stored(&links[id])?;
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
        #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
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
            self.data.memory.release(doc.bytes());
        }
        if let Some((identity, doc)) = self.data.docs.remove_entry(name) {
            self.data.memory.release(doc.bytes);
            if let Some(sequences) = &mut self.data.sequences
                && sequences.remove(&doc.order).is_some()
            {
                self.data.memory.release(64);
            }
            self.data.length -= doc.length();
            self.data.non_unit_scores -= usize::from(doc.docscore() != 1.);
            if let Some(extras) = doc.extras {
                for (field, shape) in &extras.shapes {
                    if let std::collections::btree_map::Entry::Occupied(mut entry) =
                        self.data.geometry.entry(*field)
                    {
                        entry.get_mut().remove(name, shape);
                        if entry.get().is_empty() {
                            entry.remove();
                        }
                    }
                }
                for word in extras.frequencies.keys() {
                    if let std::collections::btree_map::Entry::Occupied(mut entry) =
                        self.data.term_documents.entry(word.clone())
                    {
                        *entry.get_mut() -= 1;
                        if *entry.get() == 0 {
                            self.data.memory.release(64 + word.len());
                            entry.remove();
                        }
                    }
                }
                for &field in &extras.missing {
                    if let std::collections::btree_map::Entry::Occupied(mut entry) =
                        self.data.missing.entry(field)
                    {
                        entry.get_mut().remove(name);
                        if entry.get().is_empty() {
                            entry.remove();
                        }
                    }
                }
                for (i, values) in extras.numbers {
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
                for term in extras.terms {
                    if let std::collections::btree_map::Entry::Occupied(mut entry) =
                        self.data.terms.entry(term)
                    {
                        entry.get_mut().remove(&(doc.order, identity.clone()));
                        if entry.get().is_empty() {
                            entry.remove();
                        }
                    }
                }
            }
            #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
            for graph in self.data.mutable_graphs.values_mut() {
                let before = graph.storage_bytes();
                graph.remove(name)?;
                self.data.memory.resize(before, graph.storage_bytes())?;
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
            .field(name)
            .map(|(index, _)| index)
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
                .len()
                .checked_mul(64)
                .ok_or_else(|| invalid("ERR search index exceeds memory budget"))?;
            self.data.memory.charge(bytes)?;
            self.data.sequences = Some(
                self.data
                    .docs
                    .iter()
                    .map(|(source, doc)| (doc.order, Arc::clone(source)))
                    .collect(),
            );
        }
        Ok(())
    }

    /// Reindexing retires the old ID; moving a key preserves its ID and name.
    pub fn document_by_sequence(&self, sequence: u64) -> Option<SearchMatch<'_>> {
        let source = self.data.sequences.as_ref()?.get(&sequence)?;
        let doc = self.data.docs.get(source.as_ref())?;
        Some(doc.hit(source, sequence, 0., None, None))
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
        self.query_page(filter, knn, options, filters, parameters, None)
            .map(|(report, _)| report)
    }

    /// Apply the requested window only when posting order is final. A returned
    /// total means the caller must not paginate the matches a second time.
    pub fn query_page<'a>(
        &'a self,
        filter: &[u8],
        knn: Option<Knn<'_>>,
        options: QueryOptions,
        filters: &[QueryFilter<'_>],
        parameters: Option<&QueryParameters<'_>>,
        page: Option<std::ops::Range<usize>>,
    ) -> io::Result<(QueryResults<'a>, Option<usize>)> {
        let mut total = None;
        self.observe_query(options.dialect);
        let plan = self.filter(filter, options, filters, parameters)?;
        // The wildcard in a pure vector query selects candidates, but is not
        // a text token. A real text filter retains its own scoring tree.
        let vector_only =
            knn.is_some() && matches!(plan.scoring.as_slice(), [selection::ScorePart::Virtual]);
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
        let hit = |ordinal: usize,
                   name: &'a [u8],
                   doc: &'a Document,
                   distance|
         -> io::Result<SearchMatch<'a>> {
            if ordinal & 255 == 0 {
                options.check_deadline()?;
            }
            let (score, explanation) = rank(doc)?;
            Ok(doc.hit(name, doc.order, score, distance, explanation))
        };
        let mut matches = Vec::new();
        #[cfg(any(target_pointer_width = "32", target_family = "wasm"))]
        if knn.is_some() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        #[cfg(all(target_pointer_width = "64", not(target_family = "wasm")))]
        if let Some(knn) = &knn {
            let i = self.field(knn.field)?;
            let FieldKind::Vector(v) = self.schema.fields[i].kind else {
                return Err(invalid("ERR field is not a vector"));
            };
            let q = v.precision.decode(knn.blob, v.dim).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "SEARCH_QUERY_BAD Error parsing vector similarity query: query vector blob size ({}) does not match index's expected size ({}).",
                        knn.blob.len(),
                        v.blob_size()
                    ),
                )
            })?;
            let mut scored = Vec::new();
            if let Some(graph) = self.data.mutable_graphs.get(&i) {
                let q = quantized::Point::from_slice(v, &q);
                let size = graph.len();
                let flat = v.algorithm == Algorithm::Flat;
                let mut limit = if !flat && knn.range.is_some() {
                    v.ef_search
                } else {
                    knn.count
                }
                .min(size);
                let window = knn.ef.unwrap_or(v.ef_search);
                let selected = plan
                    .hits
                    .as_ref()
                    .filter(|hits| flat || graph.prefer_scan(hits.len(), limit, window));
                if selected.is_some() {
                    limit = knn.count.min(size);
                }
                let document = |(name, distance): (&[u8], f64)| {
                    let (name, doc) = self.data.docs.get_key_value(name)?;
                    Some((name, doc.as_ref(), distance))
                };
                if limit != 0 && flat {
                    // FLAT applies the exact radius before offering a candidate.
                    let candidates =
                        graph.flat_nearest(&q, limit, selected, knn.range.map(|r| r.0), options)?;
                    scored.reserve(candidates.len());
                    scored.extend(candidates.into_iter().filter_map(document));
                } else if limit != 0 {
                    let mut candidates;
                    loop {
                        candidates =
                            graph.nearest_with_deadline(&q, limit, window, selected, options)?;
                        if selected.is_some() {
                            break;
                        }
                        let outside = knn.range.is_some_and(|(radius, epsilon)| {
                            candidates
                                .last()
                                .is_some_and(|(_, d)| *d > radius + radius.abs() * epsilon)
                        });
                        if let Some(hits) = &plan.hits {
                            candidates.retain(|(name, _)| hits.contains(name));
                        }
                        if limit == size
                            || outside
                            || (knn.range.is_none() && candidates.len() >= knn.count)
                        {
                            break;
                        }
                        limit = limit.saturating_mul(2).min(size);
                    }
                    scored.extend(
                        candidates
                            .into_iter()
                            .filter(|(_, distance)| {
                                knn.range.is_none_or(|(radius, _)| *distance <= radius)
                            })
                            .filter_map(document),
                    );
                }
            }
            let compare = |a: &(&Arc<[u8]>, &Document, f64), b: &(&Arc<[u8]>, &Document, f64)| {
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
            matches.reserve(scored.len());
            for (ordinal, (name, doc, distance)) in scored.into_iter().enumerate() {
                matches.push(hit(ordinal, name, doc, Some(distance))?);
            }
        }
        if knn.is_none() {
            // A single TAG contributes frequency one. BM25STD ties when no
            // text length or document weight can distinguish these hits.
            let ordered = matches!(plan.hits, Some(selection::Names::Posting(..)));
            let page = if let Some(page) = page
                && ordered
                && (!plan.rank_by_score
                    || (options.scorer == Scorer::Bm25Std
                        && self.data.length == 0
                        && self.data.non_unit_scores == 0
                        && matches!(plan.scoring.as_slice(), [selection::ScorePart::Term(t)] if t.tag)))
            {
                total = plan.hits.as_ref().map(selection::Names::len);
                page
            } else {
                0..usize::MAX
            };
            if let Some(selection::Names::Posting(posting, ..)) = &plan.hits {
                matches.reserve(page.end.min(posting.len()).saturating_sub(page.start));
                for (ordinal, (name, doc)) in posting
                    .iter()
                    .take(page.end)
                    .skip(page.start)
                    .filter_map(|(_, key)| self.data.docs.get_key_value(key.as_ref()))
                    .enumerate()
                {
                    matches.push(hit(ordinal, name, doc, None)?);
                }
            } else {
                let mut docs = if let Some(names) = &plan.hits {
                    names
                        .iter()
                        .filter_map(|name| self.data.docs.get_key_value(name))
                        .collect::<Vec<_>>()
                } else {
                    self.data.docs.iter().collect::<Vec<_>>()
                };
                matches.reserve(docs.len());
                docs.sort_unstable_by(|(ka, a), (kb, b)| a.order.cmp(&b.order).then(ka.cmp(kb)));
                for (ordinal, (name, doc)) in docs.into_iter().enumerate() {
                    matches.push(hit(ordinal, name, doc, None)?);
                }
            }
        }
        options.check_deadline()?;
        Ok((
            QueryResults {
                matches,
                prefix_expansions_limited: plan.prefix_expansions_limited,
                postings_read: plan.postings_read,
                rank_by_score: plan.rank_by_score,
                text_matches: options
                    .collect_text_matches
                    .then(|| TextMatches::new(plan.scoring, options.deadline)),
            },
            total,
        ))
    }
}

fn argument_error(message: impl Into<String>) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, message.into())
}
