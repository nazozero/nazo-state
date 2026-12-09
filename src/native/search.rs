//! A secondary index over Redis hash or JSON documents.
use std::time::Instant;

#[derive(Clone, Copy)]
pub struct ShardStamp {
    pub(crate) epoch: u64,
    pub(crate) deadline: Option<Instant>,
}

use super::{
    DocumentPath, Native, Quantization, VectorAdd, invalid, json, ordered::Ordered,
    vector::GraphMetric,
};
use crate::{ByteStore, DatabaseId};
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
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct VectorField {
    pub algorithm: Algorithm,
    pub metric: Metric,
    pub precision: Precision,
    pub dim: usize,
    pub m: usize,
    pub ef_build: usize,
    pub ef_search: usize,
}
#[derive(Clone, Serialize, Deserialize)]
pub enum FieldKind {
    Text,
    Tag(u8),
    Numeric,
    Vector(VectorField),
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Field {
    pub source: Vec<u8>,
    pub name: Vec<u8>,
    pub kind: FieldKind,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Schema {
    pub source: DocumentKind,
    pub prefixes: Vec<Vec<u8>>,
    pub fields: Vec<Field>,
}

impl Precision {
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
    fn graph(self) -> GraphMetric {
        match self {
            Self::Cosine => GraphMetric::Cosine,
            Self::Ip => GraphMetric::Ip,
            Self::L2 => GraphMetric::L2,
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
    bytes: usize,
    shard: usize,
    raw: Arc<[u8]>,
    fields: Vec<(Vec<u8>, Vec<u8>)>,
    terms: Vec<(usize, Vec<u8>)>,
    vectors: BTreeMap<usize, Vec<f64>>,
    numbers: BTreeMap<usize, f64>,
    order: u64,
}

#[derive(Default)]
struct Data {
    docs: BTreeMap<Vec<u8>, Document>,
    terms: BTreeMap<(usize, Vec<u8>), BTreeSet<Vec<u8>>>,
    graphs: BTreeMap<usize, Native<ByteStore>>,
    stamps: Vec<ShardStamp>,
    order: u64,
    bytes: usize,
}

pub struct SearchIndex {
    schema: Schema,
    paths: Vec<DocumentPath>,
    data: Data,
}

pub struct Knn<'a> {
    pub field: &'a [u8],
    pub blob: &'a [u8],
    pub count: usize,
    pub ef: Option<usize>,
    pub range: Option<(f64, f64)>,
}
pub struct SearchMatch<'a> {
    pub name: &'a [u8],
    pub distance: Option<f64>,
    pub fields: &'a [(Vec<u8>, Vec<u8>)],
}

impl SearchMatch<'_> {
    pub fn project(
        &self,
        schema: &Schema,
        name: &[u8],
    ) -> io::Result<Option<std::borrow::Cow<'_, [u8]>>> {
        use std::borrow::Cow;
        let source = schema
            .fields
            .iter()
            .find(|f| f.name == name)
            .map_or(name, |f| f.source.as_slice());
        if let Some((_, v)) = self.fields.iter().find(|(k, _)| k == source) {
            return Ok(Some(Cow::Borrowed(v)));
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
        Ok(vals.first().map(|v| {
            Cow::Owned(if let Value::String(s) = v {
                s.as_bytes().to_vec()
            } else {
                v.to_string().into_bytes()
            })
        }))
    }
}
pub type ShardVisit<'a> = dyn FnMut(usize, Option<(&[u8], &[u8])>) -> io::Result<bool> + 'a;
impl SearchIndex {
    pub fn new(schema: Schema) -> io::Result<Self> {
        if schema.fields.is_empty() || schema.fields.len() > 1024 {
            return Err(invalid("ERR invalid search schema"));
        }
        let mut names = BTreeSet::new();
        let mut paths = Vec::new();
        for field in &schema.fields {
            if !names.insert(&field.name) {
                return Err(invalid("ERR duplicate field"));
            }
            if schema.source == DocumentKind::Json {
                paths.push(DocumentPath::parse(&field.source)?);
            }
            if let FieldKind::Vector(v) = field.kind
                && (!(1..=super::MAX_VECTOR_DIMENSIONS).contains(&v.dim)
                    || !(4..=4096).contains(&v.m)
                    || !(1..=1000000).contains(&v.ef_build)
                    || !(1..=1000000).contains(&v.ef_search))
            {
                return Err(invalid("ERR invalid vector index parameters"));
            }
        }
        Ok(Self {
            schema,
            paths,
            data: Data::default(),
        })
    }
    pub fn schema(&self) -> &Schema {
        &self.schema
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
        let mut doc = Document {
            bytes: 256 + raw.len() * 2 + name.len(),
            shard,
            raw: Arc::clone(&raw),
            fields: Vec::new(),
            terms: Vec::new(),
            vectors: BTreeMap::new(),
            numbers: BTreeMap::new(),
            order: 0,
        };
        let json = if self.schema.source == DocumentKind::Json {
            let text = json::body(&raw)?;
            doc.fields.push((b"$".to_vec(), text.to_vec()));
            Some(serde_json::from_slice::<Value>(text).map_err(io::Error::other)?)
        } else {
            let mut packed = Ordered::open(Some(&raw), b'h')?.pack;
            charge(&mut doc.bytes, packed.count.saturating_mul(64))?;
            for _ in 0..packed.count {
                doc.fields
                    .push((packed.one()?.to_vec(), packed.one()?.to_vec()));
            }
            packed.done()?;
            None
        };

        for (i, field) in self.schema.fields.iter().enumerate() {
            let mut strings = Vec::new();
            if let Some(obj) = json.as_ref() {
                let matches = self.paths[i].matches(obj)?;
                if matches.is_empty() {
                    continue;
                }
                if let FieldKind::Vector(v) = field.kind {
                    let Some(array) = matches[0].as_array() else {
                        return Ok(None);
                    };
                    if array.len() != v.dim {
                        return Ok(None);
                    }
                    charge(&mut doc.bytes, 128 + v.dim * 12 + v.m * 16)?;
                    let Some(vec) = array.iter().map(Value::as_f64).collect::<Option<Vec<_>>>()
                    else {
                        return Ok(None);
                    };
                    doc.vectors.insert(i, vec);
                    continue;
                }
                for value in matches {
                    match value {
                        Value::String(s) => strings.push(s.as_bytes().to_vec()),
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
                let Some((_, bytes)) = doc.fields.iter().find(|(n, _)| *n == field.source) else {
                    continue;
                };
                if let FieldKind::Vector(v) = field.kind {
                    charge(&mut doc.bytes, 128 + v.dim * 12 + v.m * 16)?;
                    let Some(vec) = v.precision.decode(bytes, v.dim) else {
                        return Ok(None);
                    };
                    doc.vectors.insert(i, vec);
                    continue;
                }
                strings.push(bytes.clone());
            }
            for value in strings {
                match field.kind {
                    FieldKind::Text => {
                        for token in value
                            .split(|c| c.is_ascii_whitespace() || c.is_ascii_punctuation())
                            .filter(|s| !s.is_empty())
                        {
                            charge(&mut doc.bytes, 128 + name.len() + token.len() * 2)?;
                            doc.terms.push((i, token.to_ascii_lowercase()));
                        }
                    }
                    FieldKind::Tag(sep) => {
                        for tag in value
                            .split(|&c| c == sep)
                            .map(<[u8]>::trim_ascii)
                            .filter(|s| !s.is_empty())
                        {
                            charge(&mut doc.bytes, 128 + name.len() + tag.len() * 2)?;
                            doc.terms.push((i, tag.to_ascii_lowercase()));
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
                        doc.numbers.insert(i, n);
                    }
                    FieldKind::Vector(_) => unreachable!(),
                }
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
        let mut changes = Vec::new();
        let mut seen = BTreeSet::new();
        let mut shards = BTreeSet::new();
        let mut charged = 0usize;
        let stamps = snapshot(&self.data.stamps, &mut |id, row| {
            let Some((physical, raw)) = row else {
                shards.insert(id);
                return Ok(false);
            };
            let Some(key) = DatabaseId(0).logical_key(physical) else {
                return Ok(false);
            };
            let matches_type = match self.schema.source {
                DocumentKind::Hash => {
                    raw.starts_with(&[super::ESC, b'h']) || raw.starts_with(&[super::ESC, b'H'])
                }
                DocumentKind::Json => raw.starts_with(&[super::ESC, b'j']),
            };
            if !matches_type
                || !self
                    .schema
                    .prefixes
                    .iter()
                    .any(|prefix| key.starts_with(prefix))
            {
                return Ok(false);
            }
            charge(&mut charged, 64 + key.len())?;
            seen.insert(key.to_vec());
            if self
                .data
                .docs
                .get(key)
                .is_none_or(|d| d.raw.as_ref() != raw)
            {
                charge(&mut charged, raw.len() + key.len() + 64)?;
                changes.push((id, key.to_vec(), Arc::<[u8]>::from(raw)));
            }
            Ok(true)
        })?;
        if shards.is_empty() {
            return Ok(());
        }
        let deletes = self
            .data
            .docs
            .iter()
            .filter(|(k, d)| shards.contains(&d.shard) && !seen.contains(*k))
            .map(|(k, _)| k.clone())
            .collect::<Vec<_>>();
        let result = (|| {
            for name in deletes {
                self.remove(&name)?;
            }
            for (id, name, raw) in changes {
                let parsed = self.parse_document(id, &name, raw)?;
                let old_order = self.data.docs.get(&name).map(|d| d.order);
                self.remove(&name)?;
                if let Some(mut doc) = parsed {
                    charge(&mut self.data.bytes, doc.bytes)?;
                    doc.order = old_order.unwrap_or_else(|| {
                        self.data.order += 1;
                        self.data.order
                    });
                    for (idx, vector) in &doc.vectors {
                        let FieldKind::Vector(v) = self.schema.fields[*idx].kind else {
                            unreachable!()
                        };
                        if v.algorithm == Algorithm::Hnsw {
                            let graph = self
                                .data
                                .graphs
                                .entry(*idx)
                                .or_insert_with(|| Native::new(ByteStore::new(1)));
                            let coords: Vec<_> = vector.iter().map(|v| *v as f32).collect();
                            graph.vadd_metric(
                                b"g",
                                &name,
                                &coords,
                                VectorAdd {
                                    quantization: Quantization::Float,
                                    m: v.m,
                                    ef: v.ef_build,
                                    ..Default::default()
                                },
                                v.metric.graph(),
                            )?;
                        }
                    }
                    for term in &doc.terms {
                        self.data
                            .terms
                            .entry(term.clone())
                            .or_default()
                            .insert(name.clone());
                    }
                    self.data.docs.insert(name, doc);
                }
            }
            Ok(())
        })();
        if result.is_err() {
            self.data = Data::default();
            return result;
        }
        self.data.stamps = stamps;
        Ok(())
    }

    fn remove(&mut self, name: &[u8]) -> io::Result<()> {
        if let Some(doc) = self.data.docs.remove(name) {
            self.data.bytes -= doc.bytes;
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
                if let Some(graph) = self.data.graphs.get(id) {
                    graph.vrem(b"g", name)?;
                }
            }
        }
        Ok(())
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

    fn filter(&self, query: &[u8]) -> io::Result<Option<BTreeSet<Vec<u8>>>> {
        let query = query.trim_ascii();
        if query == b"*" {
            return Ok(None);
        }
        if query.is_empty() {
            return Err(invalid("ERR invalid search query"));
        }
        if let Some(bracket) = query.strip_prefix(b"@").and_then(|q| {
            q.iter()
                .position(|x| *x == b':')
                .map(|p| (&q[..p], &q[p + 1..]))
        }) {
            let (name, value) = bracket;
            let i = self.field(name)?;
            if let Some(range) = value.strip_prefix(b"[").and_then(|v| v.strip_suffix(b"]")) {
                let vals = std::str::from_utf8(range)
                    .map_err(|_| invalid("ERR invalid numeric range"))?
                    .split_whitespace()
                    .map(|v| v.parse::<f64>())
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| invalid("ERR invalid numeric range"))?;
                if vals.len() != 2 {
                    return Err(invalid("ERR invalid numeric range"));
                }
                return Ok(Some(
                    self.data
                        .docs
                        .iter()
                        .filter_map(|(name, d)| {
                            d.numbers
                                .get(&i)
                                .filter(|v| vals[0] <= **v && **v <= vals[1])
                                .map(|_| name.clone())
                        })
                        .collect(),
                ));
            }
            let val = value
                .strip_prefix(b"{")
                .and_then(|v| v.strip_suffix(b"}"))
                .unwrap_or(value);
            let mut names = BTreeSet::new();
            for term in val.split(|b| *b == b'|') {
                if let Some(hits) = self.data.terms.get(&(i, term.to_ascii_lowercase())) {
                    names.extend(hits.iter().cloned());
                }
            }
            return Ok(Some(names));
        }
        let mut names: Option<BTreeSet<Vec<u8>>> = None;
        for word in query
            .split(u8::is_ascii_whitespace)
            .filter(|s| !s.is_empty())
        {
            if word.iter().any(|c| c.is_ascii_punctuation()) {
                return Err(invalid("ERR unsupported search query expression"));
            }
            let mut matches = BTreeSet::new();
            for (i, f) in self.schema.fields.iter().enumerate() {
                if matches!(f.kind, FieldKind::Text)
                    && let Some(hits) = self.data.terms.get(&(i, word.to_ascii_lowercase()))
                {
                    matches.extend(hits.iter().cloned());
                }
            }
            if let Some(names) = &mut names {
                names.retain(|v| matches.contains(v));
            } else {
                names = Some(matches);
            }
        }
        Ok(names)
    }

    pub fn query<'a>(
        &'a self,
        filter: &[u8],
        knn: Option<Knn<'_>>,
    ) -> io::Result<Vec<SearchMatch<'a>>> {
        let selected = self.filter(filter)?;
        let include = |key: &[u8]| selected.as_ref().is_none_or(|s| s.contains(key));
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
            let mut names = Vec::new();
            if let Some(g) = self.data.graphs.get(&i) {
                let coords = q.iter().map(|x| *x as f32).collect::<Vec<_>>();
                let size = g.vcard(b"g")?;
                let mut limit = if knn.range.is_some() {
                    v.ef_search
                } else {
                    knn.count
                }
                .min(size);
                while limit > 0 {
                    names =
                        g.nearest_documents(b"g", &coords, limit, knn.ef.unwrap_or(v.ef_search))?;
                    let outside = knn.range.is_some_and(|(radius, epsilon)| {
                        names
                            .last()
                            .and_then(|key| self.data.docs.get(key))
                            .and_then(|d| d.vectors.get(&i))
                            .is_some_and(|coords| {
                                v.metric.distance(v.precision, &q, coords)
                                    > radius + radius.abs() * epsilon
                            })
                    });
                    names.retain(|n| include(n));
                    if limit == size || outside || (knn.range.is_none() && names.len() >= knn.count)
                    {
                        break;
                    }
                    limit = limit.saturating_mul(2).min(size);
                }
            } else if v.algorithm == Algorithm::Flat {
                names.extend(self.data.docs.keys().filter(|n| include(n)).cloned());
            }
            let mut scored = names
                .into_iter()
                .filter_map(|name| {
                    let (name, d) = self.data.docs.get_key_value(&name)?;
                    let distance = v.metric.distance(v.precision, &q, d.vectors.get(&i)?);
                    knn.range
                        .is_none_or(|(r, _)| distance <= r)
                        .then_some((name, d, distance))
                })
                .collect::<Vec<_>>();
            scored.sort_unstable_by(|a, b| a.2.total_cmp(&b.2).then(a.0.cmp(b.0)));
            matches.extend(
                scored
                    .into_iter()
                    .take(knn.count)
                    .map(|(name, doc, distance)| SearchMatch {
                        name,
                        fields: &doc.fields,
                        distance: Some(distance),
                    }),
            );
        } else {
            let mut docs = self
                .data
                .docs
                .iter()
                .filter(|(key, _)| include(key))
                .collect::<Vec<_>>();
            docs.sort_unstable_by_key(|(_, d)| d.order);
            matches.extend(docs.into_iter().map(|(name, doc)| SearchMatch {
                name,
                fields: &doc.fields,
                distance: None,
            }));
        }
        Ok(matches)
    }
}
