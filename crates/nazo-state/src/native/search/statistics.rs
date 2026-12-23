//! Statistics describe the native index's actual work and owned payloads.
//! They do not manufacture Redis allocation sizes or background GC activity.
use super::{Document, FieldKind, SearchIndex};
use std::{
    collections::BTreeMap,
    fmt, io,
    mem::{size_of, size_of_val},
    sync::{
        Arc, OnceLock,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Debug)]
pub struct IndexFailure {
    pub key: Vec<u8>,
    pub message: String,
    /// Monotonic time since this process first recorded an index failure.
    pub time: Duration,
}

#[derive(Default)]
pub struct IndexErrors {
    pub count: u64,
    pub last: Option<Arc<IndexFailure>>,
}

pub(super) struct Counters {
    queries: AtomicU64,
    admin: AtomicU64,
    dialects: AtomicU8,
    pub max_id: u64,
    pub indexing: Duration,
    pub errors: IndexErrors,
    pub fields: BTreeMap<usize, IndexErrors>,
}
impl Default for Counters {
    fn default() -> Self {
        Self {
            queries: AtomicU64::new(0),
            admin: AtomicU64::new(1),
            dialects: AtomicU8::new(0),
            max_id: 0,
            indexing: Duration::ZERO,
            errors: IndexErrors::default(),
            fields: BTreeMap::new(),
        }
    }
}
impl Counters {
    pub fn reject(&mut self, key: &[u8], error: Rejection) {
        static START: OnceLock<Instant> = OnceLock::new();
        let failure = Arc::new(IndexFailure {
            key: key.to_vec(),
            message: error.message,
            time: START.get_or_init(Instant::now).elapsed(),
        });
        self.errors.count = self.errors.count.saturating_add(1);
        self.errors.last = Some(Arc::clone(&failure));
        let field = self.fields.entry(error.field).or_default();
        field.count = field.count.saturating_add(1);
        field.last = Some(failure);
    }
}

#[derive(Debug)]
pub(super) struct Rejection {
    pub field: usize,
    pub message: String,
}
impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.message.fmt(f)
    }
}
impl std::error::Error for Rejection {}
pub(super) fn rejected(field: usize, message: impl Into<String>) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        Rejection {
            field,
            message: message.into(),
        },
    )
}
pub(super) fn rejection(error: &io::Error) -> bool {
    error.get_ref().is_some_and(|error| error.is::<Rejection>())
}
pub(super) fn json_type(field: usize, value: &serde_json::Value) -> io::Error {
    let message = match value {
        serde_json::Value::String(_) => {
            "String type can represent only TEXT, TAG, GEO or GEOMETRY field"
        }
        serde_json::Value::Number(_) => "Numeric type can represent only NUMERIC field",
        serde_json::Value::Bool(_) => "Boolean type can be represent only TAG field",
        serde_json::Value::Object(_) => "Object type can represent only GEOMETRY fields",
        serde_json::Value::Array(_) => "Array type cannot represent GEOMETRY field",
        serde_json::Value::Null => "Null type is not supported",
    };
    rejected(
        field,
        format!("SEARCH_JSON_TYPE_INVALID Invalid JSON type: {message}"),
    )
}

#[derive(Default)]
pub struct VectorStatistics {
    pub bytes: usize,
    pub insertions: u64,
}

#[derive(Default)]
pub struct IndexStatistics {
    pub documents: usize,
    pub max_document_id: u64,
    pub terms: usize,
    pub records: usize,
    pub posting_containers: usize,
    /// Known live payload sizes and Vec capacities; allocator bookkeeping and
    /// opaque standard-library tree node slack are not included.
    pub document_bytes: usize,
    pub key_bytes: usize,
    pub inverted_bytes: usize,
    pub text_bytes: usize,
    pub tag_bytes: usize,
    pub vector_bytes: usize,
    pub geometry_bytes: usize,
    pub vectors: BTreeMap<usize, VectorStatistics>,
    pub queries: u64,
    pub admin: u64,
    pub dialects: u8,
    pub indexing_time: Duration,
}
impl IndexStatistics {
    pub fn memory_bytes(&self) -> usize {
        self.document_bytes
            + self.key_bytes
            + self.inverted_bytes
            + self.text_bytes
            + self.tag_bytes
            + self.vector_bytes
            + self.geometry_bytes
    }
}

// Diagnostic work is charged only while traversing a bounded snapshot. The
// ordinary statistics path is monomorphized without budget checks.
pub(super) struct StatisticsWork<const BOUNDED: bool>(usize);
impl<const BOUNDED: bool> StatisticsWork<BOUNDED> {
    pub(super) fn charge(&mut self, amount: usize) -> io::Result<()> {
        if BOUNDED {
            self.0 = self.0.checked_sub(amount).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "ERR script search statistics exceed work budget",
                )
            })?;
        }
        Ok(())
    }
}

impl SearchIndex {
    pub fn observe_admin(&self) {
        self.counters.admin.fetch_add(1, Ordering::Relaxed);
    }
    pub fn observe_query(&self, dialect: u8) {
        self.counters.queries.fetch_add(1, Ordering::Relaxed);
        if (1..=4).contains(&dialect) {
            self.counters
                .dialects
                .fetch_or(1 << (dialect - 1), Ordering::Relaxed);
        }
    }
    pub fn index_errors(&self) -> &IndexErrors {
        &self.counters.errors
    }
    pub fn field_errors(&self, field: usize) -> Option<&IndexErrors> {
        self.counters.fields.get(&field)
    }

    pub fn statistics(&self) -> IndexStatistics {
        self.statistics_with_work(&mut StatisticsWork::<false>(0))
            .expect("unbounded statistics cannot exhaust work")
    }

    pub fn statistics_bounded(&self, work: usize) -> io::Result<IndexStatistics> {
        self.statistics_with_work(&mut StatisticsWork::<true>(work))
    }

    fn statistics_with_work<const BOUNDED: bool>(
        &self,
        work: &mut StatisticsWork<BOUNDED>,
    ) -> io::Result<IndexStatistics> {
        work.charge(self.schema.fields.len())?;
        work.charge(self.schema.prefixes.len())?;
        work.charge(self.stopwords.len())?;
        work.charge(self.counters.fields.len())?;
        work.charge(self.data.rejected.len())?;
        work.charge(self.data.docs.len())?;
        work.charge(self.data.terms.len())?;
        work.charge(self.data.numbers.len())?;
        work.charge(self.data.missing.len())?;
        work.charge(self.data.term_documents.len())?;
        work.charge(self.data.mutable_graphs.len())?;
        work.charge(self.data.geometry.len())?;
        let mut result = IndexStatistics {
            documents: self.data.docs.len(),
            max_document_id: self.counters.max_id,
            terms: self.data.term_documents.len(),
            queries: self.counters.queries.load(Ordering::Relaxed),
            admin: self.counters.admin.load(Ordering::Relaxed),
            dialects: self.counters.dialects.load(Ordering::Relaxed),
            indexing_time: self.counters.indexing,
            ..Default::default()
        };
        result.document_bytes = size_of::<SearchIndex>()
            + self.schema.fields.capacity() * size_of::<super::Field>()
            + self
                .schema
                .fields
                .iter()
                .map(|field| field.name.capacity() + field.source.capacity())
                .sum::<usize>()
            + self.schema.prefixes.capacity() * size_of::<Vec<u8>>()
            + self
                .schema
                .prefixes
                .iter()
                .map(Vec::capacity)
                .sum::<usize>()
            + self
                .stopwords
                .iter()
                .map(|word| size_of::<Vec<u8>>() + word.capacity())
                .sum::<usize>();
        // The latest global failure shares its allocation with that field's
        // latest failure. Each field owns at most one historical failure.
        result.document_bytes += self
            .counters
            .fields
            .values()
            .map(|errors| {
                size_of::<(usize, IndexErrors)>()
                    + errors.last.as_ref().map_or(0, |last| {
                        size_of::<IndexFailure>()
                            + 2 * size_of::<usize>()
                            + last.key.capacity()
                            + last.message.capacity()
                    })
            })
            .sum::<usize>();
        for (key, doc) in &self.data.rejected {
            result.key_bytes += size_of::<Vec<u8>>() + key.capacity();
            result.document_bytes += size_of_val(doc) + doc.display.capacity() + doc.raw.len();
        }
        for (key, doc) in &self.data.docs {
            work.charge(doc.fields.len())?;
            work.charge(doc.terms.len())?;
            work.charge(doc.frequencies.len())?;
            work.charge(doc.numbers.len())?;
            work.charge(doc.vectors.len())?;
            result.key_bytes += size_of::<Vec<u8>>() + key.capacity();
            result.document_bytes += size_of::<Document>()
                + doc.name.capacity()
                + doc.raw.len()
                + doc.fields.capacity() * size_of::<(Vec<u8>, Vec<u8>)>()
                + doc.terms.capacity() * size_of::<(usize, Vec<u8>)>();
            result.document_bytes += doc
                .fields
                .iter()
                .map(|(name, value)| name.capacity() + value.capacity())
                .sum::<usize>();
            result.document_bytes += doc
                .terms
                .iter()
                .map(|(_, word)| word.capacity())
                .sum::<usize>();
            result.document_bytes += doc
                .frequencies
                .keys()
                .map(|word| size_of::<(Vec<u8>, usize)>() + word.capacity())
                .sum::<usize>();
            result.document_bytes += doc
                .numbers
                .values()
                .map(|values| {
                    size_of::<(usize, smallvec::SmallVec<[f64; 1]>)>()
                        + if values.spilled() {
                            values.capacity() * size_of::<f64>()
                        } else {
                            0
                        }
                })
                .sum::<usize>();
            if let Some(extras) = &doc.extras {
                result.document_bytes += size_of::<super::DocumentMetadata>()
                    + extras.missing.capacity() * size_of::<usize>()
                    + extras.shapes.capacity() * size_of::<(usize, Arc<super::geometry::Shape>)>();
            }
            for (&field, values) in &doc.vectors {
                result.document_bytes += size_of::<(usize, Arc<[f64]>)>();
                let bytes = if values.is_empty() {
                    0
                } else {
                    size_of_val(values.as_ref()) + 2 * size_of::<usize>()
                };
                result.vectors.entry(field).or_default().bytes += bytes;
            }
        }
        for ((field, word), rows) in &self.data.terms {
            work.charge(rows.len())?;
            result.records += rows.len();
            result.posting_containers += 1;
            let header = size_of::<(usize, Vec<u8>)>() + word.capacity() + size_of_val(rows);
            if matches!(self.schema.fields[*field].kind, FieldKind::Tag(_)) {
                result.tag_bytes += header;
            } else {
                result.text_bytes += header;
            }
            result.inverted_bytes += rows
                .iter()
                .map(|key| size_of::<Vec<u8>>() + key.capacity())
                .sum::<usize>();
        }
        for rows in self.data.numbers.values().chain(self.data.missing.values()) {
            work.charge(rows.len())?;
            result.records += rows.len();
            result.posting_containers += 1;
            result.inverted_bytes += size_of_val(rows)
                + 2 * size_of::<usize>()
                + rows
                    .iter()
                    .map(|key| size_of::<Vec<u8>>() + key.capacity())
                    .sum::<usize>();
        }
        result.text_bytes += self
            .data
            .term_documents
            .keys()
            .map(|word| size_of::<(Vec<u8>, usize)>() + word.capacity())
            .sum::<usize>();
        if let Some(sequences) = &self.data.sequences {
            work.charge(sequences.len())?;
            result.key_bytes += sequences
                .values()
                .map(|key| size_of::<(u64, Vec<u8>)>() + key.capacity())
                .sum::<usize>();
        }
        for (&field, graph) in &self.data.mutable_graphs {
            let vector = result.vectors.entry(field).or_default();
            vector.bytes += graph.memory_bytes(work)?;
            if matches!(
                self.schema.fields[field].kind,
                FieldKind::Vector(super::VectorField {
                    algorithm: super::Algorithm::Hnsw,
                    ..
                })
            ) {
                vector.insertions = graph.insertions();
            }
        }
        for geometry in self.data.geometry.values() {
            result.geometry_bytes += geometry.bytes_with_work(work)?;
        }
        result.vector_bytes = result.vectors.values().map(|vector| vector.bytes).sum();
        Ok(result)
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/native/search/statistics.rs"]
mod tests;
