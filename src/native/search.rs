//! A secondary index over Redis hash or JSON documents.
mod graph;
pub mod order;
mod projection;
mod quantized;
pub use quantized::Calibration;
mod selection;
mod text;
use std::time::Instant;
pub use text::default_stopwords;

/// Query admission and expansion bounds. The command service takes one
/// configuration snapshot per query; embedded callers may choose their own.
#[derive(Clone, Copy)]
pub struct QueryOptions {
    pub dialect: u8,
    pub min_prefix: usize,
    pub max_expansions: usize,
    pub verbatim: bool,
    pub no_stopwords: bool,
    pub slop: Option<usize>,
    pub in_order: bool,
}

impl Default for QueryOptions {
    fn default() -> Self {
        Self {
            dialect: 2,
            min_prefix: 2,
            max_expansions: 200,
            verbatim: false,
            no_stopwords: false,
            slop: None,
            in_order: false,
        }
    }
}

/// Tokenization rules are captured with each indexed document. Changing the
/// runtime setting affects subsequent index notifications, including rebuilds.
#[derive(Clone, Copy)]
pub struct IndexingOptions {
    pub min_stem: u32,
}
impl Default for IndexingOptions {
    fn default() -> Self {
        Self { min_stem: 4 }
    }
}

pub struct QueryResults<'a> {
    pub matches: Vec<SearchMatch<'a>>,
    pub prefix_expansions_limited: bool,
    /// Posting entries visited while evaluating TEXT, TAG and NUMERIC filters.
    /// Vector graph work is deliberately not included in this counter.
    pub postings_read: usize,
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
    Vector(VectorField),
}
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct FieldOptions {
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
        number.is_finite().then_some(number)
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
                        let bits = u16::from_le_bytes(x.try_into().ok()?);
                        let m = bits & 1023;
                        let e = (bits >> 10) & 31;
                        if e == 31 {
                            return None;
                        }
                        let n = if e == 0 {
                            f64::from(m) * 2.0f64.powi(-24)
                        } else {
                            f64::from(1024 + m) * 2.0f64.powi(i32::from(e) - 25)
                        };
                        if bits >> 15 == 0 { n } else { -n }
                    }
                    Self::Int8 => f64::from(x[0] as i8),
                    Self::Uint8 => f64::from(x[0]),
                };
                n.is_finite().then_some(n)
            })
            .collect()
    }
}

impl Metric {
    fn distance(self, precision: Precision, a: &[f64], b: &[f64]) -> f64 {
        if precision != Precision::Float64 {
            let pairs = || a.iter().zip(b).map(|(&x, &y)| (x as f32, y as f32));
            return f64::from(match self {
                Self::L2 => pairs().map(|(a, b)| (a - b) * (a - b)).sum(),
                Self::Ip => 1.0 - pairs().map(|(a, b)| a * b).sum::<f32>(),
                Self::Cosine => {
                    let x = pairs().map(|(a, _)| a * a).sum::<f32>().sqrt();
                    let y = pairs().map(|(_, b)| b * b).sum::<f32>().sqrt();
                    if x == 0. || y == 0. {
                        1.
                    } else {
                        1. - pairs().map(|(a, b)| (a / x) * (b / y)).sum::<f32>()
                    }
                }
            });
        }
        match self {
            Self::L2 => a.iter().zip(b).map(|(a, b)| (a - b) * (a - b)).sum(),
            Self::Ip => 1.0 - a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>(),
            Self::Cosine => {
                let (mut dot, mut x, mut y) = (0.0, 0.0, 0.0);
                for (&a, &b) in a.iter().zip(b) {
                    dot += a * b;
                    x += a * a;
                    y += b * b;
                }
                if x == 0.0 || y == 0.0 {
                    1.0
                } else {
                    1.0 - (dot / (x.sqrt() * y.sqrt())).clamp(-1.0, 1.0)
                }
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
struct Document {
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
    vectors: BTreeMap<usize, Arc<[f64]>>,
    numbers: BTreeMap<usize, f64>,
    order: u64,
    deadline: Option<Instant>,
    field_deadline: Option<u64>,
    legacy: bool,
}

#[derive(Default)]
struct Data {
    length: usize,
    docs: BTreeMap<Vec<u8>, Document>,
    // Cursors keep document IDs across key moves. Build this directory only
    // when a suspended pipeline needs to resolve those IDs again.
    sequences: Option<BTreeMap<u64, Vec<u8>>>,
    numbers: BTreeMap<(usize, u64), BTreeSet<Vec<u8>>>,
    terms: BTreeMap<(usize, Vec<u8>), BTreeSet<Vec<u8>>>,
    // One count per global TEXT term avoids rebuilding cross-field unions for
    // every BM25 leaf. Per-document frequencies already deduplicate fields.
    term_documents: BTreeMap<Vec<u8>, usize>,
    mutable_graphs: BTreeMap<usize, graph::Graph>,
    stamps: Vec<ShardStamp>,
    bytes: usize,
}

pub struct SearchIndex {
    schema: Schema,
    data: Data,
    calibration_dirty: bool,
    garbage: Vec<Vec<u8>>,
    stemmer: rust_stemmers::Stemmer,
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
    /// Physical source identity; multiple postings may share a display name.
    pub identity: &'a [u8],
    pub sequence: u64,
    failed: &'a std::sync::atomic::AtomicBool,
    pub score: f64,
    pub name: &'a [u8],
    pub distance: Option<f64>,
    pub fields: &'a [(Vec<u8>, Vec<u8>)],
    json_source: Option<&'a [u8]>,
}

/// Scalar values retain numeric precision until the caller renders a reply.
pub enum SearchValue<'a> {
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
            identity: self.identity,
            sequence: self.sequence,
            failed: self.failed,
            name: self.name,
            score: self.score,
            distance: self.distance,
            fields,
            json_source,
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
            value.map(|value| match value {
                SearchValue::Bytes(bytes) => bytes,
                SearchValue::Number(number) => {
                    std::borrow::Cow::Owned(number.to_string().into_bytes())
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
                })
            });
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
    pub fn take_stale_sources(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.garbage)
    }

    fn parse_document(
        &self,
        shard: usize,
        name: &[u8],
        raw: Arc<[u8]>,
    ) -> io::Result<Option<Document>> {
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
                &raw,
                now,
                IndexingOptions::default(),
            )?)
        };
        let mut doc = Document {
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
        for column in projection::columns(&raw)? {
            let i = column.index;
            if i == projection::SYNONYMS {
                let groups: Vec<(usize, Vec<u8>, usize)> =
                    serde_json::from_slice(column.value).map_err(io::Error::other)?;
                for (field, group, count) in groups {
                    if field >= self.schema.fields.len() || count > 8 * 1024 * 1024 {
                        return Err(invalid("ERR invalid projected synonym"));
                    }
                    let term = [b"+@".as_slice(), group.as_slice()].concat();
                    charge(&mut doc.bytes, count.saturating_mul(term.len() + 64))?;
                    for _ in 0..count {
                        doc.terms.push((field, term.clone()));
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
            let mut strings = Vec::new();
            if self.schema.source == DocumentKind::Json {
                let values: Vec<Value> =
                    serde_json::from_slice(column.value).map_err(io::Error::other)?;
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
                    let Some(array) = first.as_array() else {
                        return Ok(None);
                    };
                    if array.len() != v.dim {
                        return Ok(None);
                    }
                    charge(&mut doc.bytes, 128 + v.dim * 12 + v.m * 16)?;
                    let Some(vector) = array
                        .iter()
                        .map(|value| v.precision.json_value(value))
                        .collect::<Option<Vec<_>>>()
                    else {
                        return Ok(None);
                    };
                    doc.vectors.insert(i, vector.into());
                    continue;
                }
                for value in values {
                    match value {
                        Value::String(s) => strings.push(s.into_bytes()),
                        Value::Number(n) => strings.push(n.to_string().into_bytes()),
                        Value::Array(a) => strings.extend(
                            a.iter()
                                .filter_map(Value::as_str)
                                .map(|s| s.as_bytes().to_vec()),
                        ),
                        _ => {}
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
                        return Ok(None);
                    };
                    doc.vectors.insert(i, vector.into());
                    continue;
                }
                strings.push(column.value.to_vec());
            }
            for value in strings {
                match field.kind {
                    FieldKind::Text => {
                        for token in text::tokens(&value) {
                            charge(&mut doc.bytes, 128 + name.len() + token.len() * 2)?;
                            let term = text::lowercase(&token);
                            if self.stopwords.contains(&term) {
                                continue;
                            }
                            if !field.options.nostem
                                && term.len() >= indexing.min_stem as usize
                                && let Some(stem) = text::stem(&self.stemmer, &term)
                                && stem[1..] != term
                            {
                                charge(&mut doc.bytes, 128 + name.len() + stem.len() * 2)?;
                                doc.terms.push((i, stem));
                            }
                            doc.terms.push((i, term));
                        }
                    }
                    FieldKind::Tag(sep) => {
                        for tag in value
                            .split(|&c| c == sep)
                            .map(<[u8]>::trim_ascii)
                            .filter(|s| !s.is_empty())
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
                        let Some(n) = std::str::from_utf8(&value)
                            .ok()
                            .and_then(|s| s.parse::<f64>().ok())
                            .filter(|x| !x.is_nan())
                        else {
                            return Ok(None);
                        };
                        charge(&mut doc.bytes, 128 + name.len())?;
                        doc.numbers.insert(i, n);
                    }
                    FieldKind::Vector(_) => unreachable!(),
                }
            }
        }
        for term in &doc.terms {
            if matches!(self.schema.fields[term.0].kind, FieldKind::Text) {
                let raw = !term.1.starts_with(b"+");
                let weight = self.schema.fields[term.0].options.weight as f32;
                let frequency = ((weight * if raw { 1. } else { 0.2 }) as u32).max(1) as usize;
                if raw {
                    doc.length += frequency;
                }
                charge(&mut doc.bytes, 64 + term.1.len())?;
                *doc.frequencies.entry(term.1.clone()).or_default() += frequency;
            }
        }
        doc.terms.sort_unstable();
        doc.terms.dedup();
        Ok(Some(doc))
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
        let legacy = self.data.stamps.is_empty() || self.data.docs.values().any(|doc| doc.legacy);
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
        let deletes: Vec<_> = self
            .data
            .docs
            .iter()
            .filter(|(source, doc)| {
                (shards.contains(&doc.shard) && !seen.contains(*source))
                    || (shards.contains(&doc.source_shard) && !sources.contains_key(*source))
            })
            .map(|(source, _)| source.clone())
            .collect();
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
                let live = sources
                    .get(&change.source)
                    .map(|source| (source.shard, source.deadline, source.field_deadline))
                    .or_else(|| {
                        old.filter(|doc| !shards.contains(&doc.source_shard))
                            .map(|doc| (doc.source_shard, doc.deadline, doc.field_deadline))
                    });
                let Some((source_shard, deadline, _field_deadline)) = live else {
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
                            raw,
                            now,
                            IndexingOptions::default(),
                        )?),
                        None => Arc::clone(&change.projection),
                    }
                } else {
                    Arc::clone(&change.projection)
                };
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
                    for graph in self.data.mutable_graphs.values_mut() {
                        graph.set_sequence(&change.source, change.sequence);
                    }
                    continue;
                }
                let parsed = self.parse_document(change.shard, &change.display, raw)?;
                self.remove(&change.source)?;
                if let Some(mut doc) = parsed {
                    charge(&mut self.data.bytes, doc.bytes)?;
                    doc.order = change.sequence;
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
                    for (&i, &n) in &doc.numbers {
                        self.data
                            .numbers
                            .entry((i, selection::numeric_key(n)))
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
                }
            }
            // Keep expiry observations fresh even when indexed values did not change.
            for (source, live) in sources {
                if let Some(doc) = self.data.docs.get_mut(&source) {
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
        if let Some(doc) = self.data.docs.remove(name) {
            self.data.bytes -= doc.bytes;
            if let Some(sequences) = &mut self.data.sequences
                && let Some(source) = sequences.remove(&doc.order)
            {
                self.data.bytes -= 64 + source.len();
            }
            self.data.length -= doc.length;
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
            for (i, n) in doc.numbers {
                if let std::collections::btree_map::Entry::Occupied(mut entry) =
                    self.data.numbers.entry((i, selection::numeric_key(n)))
                {
                    entry.get_mut().remove(name);
                    if entry.get().is_empty() {
                        entry.remove();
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
            if matches!(self.schema.fields[*i].kind, FieldKind::Text) && !term.starts_with(b"+") {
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

    fn rank(&self, doc: &Document, terms: &selection::ScoreTerms) -> f64 {
        let avg = self.data.length as f64 / self.data.docs.len().max(1) as f64;
        let penalty = f64::from(1.2f32)
            * (f64::from(1.0f32 - 0.75f32) + f64::from(0.75f32 * doc.length as f32) / avg);
        fn score(doc: &Document, term: &selection::ScorePart, penalty: f64) -> Option<f64> {
            use selection::ScorePart;
            let (frequency, idf) = match term {
                ScorePart::Term(term) => {
                    let count = *doc.frequencies.get(&term.word).unwrap_or(&0) as f64;
                    if count == 0.
                        || !term.fields.iter().any(|&field| {
                            doc.terms
                                .binary_search_by(|(index, word)| {
                                    index.cmp(&field).then_with(|| word.cmp(&term.word))
                                })
                                .is_ok()
                        })
                    {
                        return None;
                    }
                    (count, term.idf)
                }
                ScorePart::Virtual => (1., 1.),
                ScorePart::Group {
                    parts,
                    first,
                    eligible,
                } => {
                    if eligible
                        .as_ref()
                        .is_some_and(|ids| !ids.contains(&doc.order))
                    {
                        return None;
                    }
                    let mut values = parts.iter().filter_map(|part| score(doc, part, penalty));
                    let value = values.next()?;
                    return Some(if *first {
                        value
                    } else {
                        values.fold(value, |sum, value| sum + value)
                    });
                }
            };
            Some(idf * frequency * f64::from(1.2f32 + 1.) / (frequency + penalty))
        }
        terms
            .iter()
            .filter_map(|term| score(doc, term, penalty))
            .fold(0., |sum, value| sum + value)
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
            identity: source,
            sequence,
            failed: &doc.load_failed,
            score: 0.,
            name: &doc.name,
            distance: None,
            fields: &doc.fields,
            json_source: None,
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
        let plan = self.filter(filter, options)?;
        let include = |key: &[u8]| plan.hits.as_ref().is_none_or(|s| s.contains(key));
        let rank = |doc: &Document| self.rank(doc, &plan.scoring);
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
            let exact = |key: &[u8]| {
                self.data
                    .docs
                    .get(key)
                    .and_then(|d| d.vectors.get(&i))
                    .map(|coords| v.metric.distance(v.precision, &q, coords))
            };
            let mut candidates = Vec::new();
            if let Some(graph) = self.data.mutable_graphs.get(&i) {
                let size = graph.len();
                let mut limit = if knn.range.is_some() {
                    v.ef_search
                } else {
                    knn.count
                }
                .min(size);
                while limit > 0 {
                    let window = knn.ef.unwrap_or(v.ef_search);
                    candidates = graph.nearest(&q, limit, window);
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
            } else if v.algorithm == Algorithm::Flat {
                candidates.extend(
                    self.data
                        .docs
                        .keys()
                        .filter(|n| include(n))
                        .filter_map(|n| Some((n.clone(), exact(n)?))),
                );
            }
            let mut scored = candidates
                .into_iter()
                .filter_map(|(name, distance)| {
                    let (name, d) = self.data.docs.get_key_value(&name)?;
                    knn.range
                        .is_none_or(|(radius, _)| distance <= radius)
                        .then_some((name, d, distance))
                })
                .collect::<Vec<_>>();
            scored.sort_unstable_by(|a, b| {
                a.2.total_cmp(&b.2)
                    .then(a.1.order.cmp(&b.1.order))
                    .then(a.0.cmp(b.0))
            });
            matches.extend(
                scored
                    .into_iter()
                    .take(knn.count)
                    .map(|(name, doc, distance)| SearchMatch {
                        score: rank(doc),
                        identity: name,
                        sequence: doc.order,
                        failed: &doc.load_failed,
                        name: &doc.name,
                        fields: &doc.fields,
                        json_source: None,
                        distance: Some(distance),
                    }),
            );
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
            matches.extend(docs.into_iter().map(|(name, doc)| SearchMatch {
                score: rank(doc),
                identity: name,
                sequence: doc.order,
                failed: &doc.load_failed,
                name: &doc.name,
                fields: &doc.fields,
                json_source: None,
                distance: None,
            }));
        }
        Ok(QueryResults {
            matches,
            prefix_expansions_limited: plan.prefix_expansions_limited,
            postings_read: plan.postings_read,
        })
    }
}
