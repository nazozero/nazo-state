//! Schema and live index statistics. Index refresh is synchronous.
use crate::{resp, resp_codec::RespVersion};
use nazo_state::native::search::{
    Algorithm, DocumentKind, FieldKind, IndexErrors, IndexStatistics, Metric, Precision,
    SearchIndex,
};

// The diagnostic has one projection. The wire encoder remains a direct Vec
// sink; scripts use a bounded flat typed page and never serialize RESP.
pub(super) trait Sink {
    fn aggregate(&mut self, kind: u8, count: usize);
    fn text(&mut self, kind: u8, value: &[u8]);
    fn integer(&mut self, value: i64);
}

impl Sink for Vec<u8> {
    fn aggregate(&mut self, kind: u8, count: usize) {
        super::header(self, kind, count);
    }
    fn text(&mut self, kind: u8, value: &[u8]) {
        if kind == b'$' {
            resp::bulk(self, Some(value));
            return;
        }
        self.push(kind);
        self.extend(value.iter().map(|&c| {
            if kind == b'+' && matches!(c, b'\r' | b'\n') {
                b' '
            } else {
                c
            }
        }));
        self.extend_from_slice(b"\r\n");
    }
    fn integer(&mut self, value: i64) {
        resp::int(self, value);
    }
}
fn simple(out: &mut impl Sink, value: &[u8]) {
    out.text(b'+', value);
}
fn bulk(out: &mut impl Sink, value: Option<&[u8]>) {
    out.text(b'$', value.expect("info never emits a null bulk"));
}
fn int(out: &mut impl Sink, value: i64) {
    out.integer(value);
}
fn header(out: &mut impl Sink, kind: u8, count: usize) {
    out.aggregate(kind, count);
}
fn pair(out: &mut impl Sink, key: &[u8], value: &[u8]) {
    simple(out, key);
    simple(out, value);
}
fn number(out: &mut impl Sink, key: &[u8], value: usize) {
    simple(out, key);
    int(out, value.min(i64::MAX as usize) as i64);
}
fn counter(out: &mut impl Sink, key: &[u8], value: u64) {
    simple(out, key);
    int(out, value.min(i64::MAX as u64) as i64);
}
fn map(out: &mut impl Sink, modern: bool, pairs: usize) {
    header(
        out,
        if modern { b'%' } else { b'*' },
        if modern { pairs } else { pairs * 2 },
    );
}
fn floating(out: &mut impl Sink, modern: bool, value: f64) {
    let value = if value.is_nan() {
        "nan".to_owned()
    } else {
        super::query::score(value)
    };
    if modern {
        out.text(b',', value.as_bytes());
    } else {
        bulk(out, Some(value.as_bytes()));
    }
}

fn errors(out: &mut impl Sink, modern: bool, errors: Option<&IndexErrors>, background: bool) {
    map(out, modern, 3 + usize::from(background));
    counter(
        out,
        b"indexing failures",
        errors.map_or(0, |errors| errors.count),
    );
    let last = errors.and_then(|errors| errors.last.as_deref());
    pair(
        out,
        b"last indexing error",
        last.map_or(b"N/A", |last| last.message.as_bytes()),
    );
    simple(out, b"last indexing error key");
    bulk(out, Some(last.map_or(b"N/A", |last| last.key.as_slice())));
    if background {
        pair(out, b"background indexing status", b"OK");
    }
}

pub(super) struct Context {
    pub global_cursors: usize,
    pub index_cursors: usize,
    pub cursor_limit: usize,
}

pub(super) fn write(
    index: &SearchIndex,
    name: &[u8],
    context: Context,
    v: RespVersion,
    out: &mut Vec<u8>,
) {
    project(index, name, context, v, &index.statistics(), out);
}

fn project(
    index: &SearchIndex,
    name: &[u8],
    context: Context,
    v: RespVersion,
    stats: &IndexStatistics,
    out: &mut impl Sink,
) {
    let modern = v == RespVersion::Resp3;
    let schema = index.schema();
    let custom_stopwords = schema.options.custom_stopwords
        || schema.stopwords != nazo_state::native::search::default_stopwords();
    map(out, modern, 35 + usize::from(custom_stopwords));
    pair(out, b"index_name", name);
    simple(out, b"index_options");
    let options = &schema.options;
    let flags: Vec<_> = [
        (options.no_frequencies, b"NOFREQS".as_slice()),
        (options.no_fields, b"NOFIELDS"),
        (options.no_offsets, b"NOOFFSETS"),
        (options.no_highlight, b"NOHL"),
        (options.max_text_fields, b"MAXTEXTFIELDS"),
    ]
    .into_iter()
    .filter_map(|(enabled, name)| enabled.then_some(name))
    .collect();
    header(out, b'*', flags.len());
    for flag in flags {
        simple(out, flag);
    }
    simple(out, b"index_definition");
    map(
        out,
        modern,
        4 + usize::from(options.filter.is_some())
            + usize::from(schema.language != "english")
            + usize::from(options.language_field.is_some())
            + usize::from(options.score_field.is_some())
            + usize::from(options.payload_field.is_some()),
    );
    pair(
        out,
        b"key_type",
        if schema.source == DocumentKind::Json {
            b"JSON"
        } else {
            b"HASH"
        },
    );
    simple(out, b"prefixes");
    header(out, b'*', schema.prefixes.len());
    for p in &schema.prefixes {
        simple(out, p);
    }
    if let Some(filter) = &options.filter {
        pair(out, b"filter", filter.source());
    }
    if schema.language != "english" {
        pair(out, b"default_language", schema.language.as_bytes());
    }
    if let Some(field) = &options.language_field {
        pair(out, b"language_field", field);
    }
    simple(out, b"default_score");
    floating(out, modern, options.score());
    if let Some(field) = &options.score_field {
        pair(out, b"score_field", field);
    }
    if let Some(field) = &options.payload_field {
        pair(out, b"payload_field", field);
    }
    pair(out, b"indexes_all", b"false");
    simple(out, b"attributes");
    header(out, b'*', schema.fields.len());
    for f in &schema.fields {
        let extra = match &f.kind {
            FieldKind::Text | FieldKind::Tag(_) => 1,
            FieldKind::Numeric | FieldKind::Geo => 0,
            FieldKind::GeoShape(_) => 1,
            FieldKind::Vector(v) => {
                4 + match v.algorithm {
                    Algorithm::Flat => 0,
                    Algorithm::Hnsw => 3 + if v.training.is_some() { 2 } else { 0 },
                    Algorithm::Vamana => 3 + usize::from(v.training.is_some()),
                }
            }
        };
        let flags = [
            (f.options.sortable, b"SORTABLE".as_slice()),
            (
                f.options.unnormalized
                    || (schema.source == DocumentKind::Json && f.options.sortable),
                b"UNF",
            ),
            (f.options.nostem, b"NOSTEM"),
            (f.options.noindex, b"NOINDEX"),
            (f.options.case_sensitive, b"CASESENSITIVE"),
            (f.options.index_empty, b"INDEXEMPTY"),
            (f.options.index_missing, b"INDEXMISSING"),
        ]
        .into_iter()
        .filter_map(|(flag, name)| flag.then_some(name))
        .collect::<Vec<_>>();
        if modern {
            map(out, true, 4 + extra);
        } else {
            header(out, b'*', (3 + extra) * 2 + flags.len());
        }
        pair(out, b"identifier", &f.source);
        pair(out, b"attribute", &f.name);
        match &f.kind {
            FieldKind::Text => {
                pair(out, b"type", b"TEXT");
                simple(out, b"WEIGHT");
                let weight = super::query::score(f.options.weight);
                if modern {
                    out.text(b',', weight.as_bytes());
                } else {
                    bulk(out, Some(weight.as_bytes()));
                }
            }
            FieldKind::Tag(sep) => {
                pair(out, b"type", b"TAG");
                pair(
                    out,
                    b"SEPARATOR",
                    if *sep == 0 {
                        b""
                    } else {
                        std::slice::from_ref(sep)
                    },
                );
            }
            FieldKind::Numeric => pair(out, b"type", b"NUMERIC"),
            FieldKind::Geo => pair(out, b"type", b"GEO"),
            FieldKind::GeoShape(coordinates) => {
                pair(out, b"type", b"GEOSHAPE");
                pair(out, b"coord_system", coordinates.name());
            }
            FieldKind::Vector(v) => {
                pair(out, b"type", b"VECTOR");
                pair(
                    out,
                    b"algorithm",
                    match v.algorithm {
                        Algorithm::Flat => b"FLAT",
                        Algorithm::Hnsw => b"HNSW",
                        Algorithm::Vamana => b"SVS-VAMANA",
                    },
                );
                pair(
                    out,
                    b"data_type",
                    match v.precision {
                        Precision::Float32 => b"FLOAT32",
                        Precision::Float64 => b"FLOAT64",
                        Precision::Float16 => b"FLOAT16",
                        Precision::BFloat16 => b"BFLOAT16",
                        Precision::Int8 => b"INT8",
                        Precision::Uint8 => b"UINT8",
                    },
                );
                number(out, b"dim", v.dim);
                pair(
                    out,
                    b"distance_metric",
                    match v.metric {
                        Metric::Cosine => b"COSINE",
                        Metric::L2 => b"L2",
                        Metric::Ip => b"IP",
                    },
                );
                match v.algorithm {
                    Algorithm::Flat => {}
                    Algorithm::Hnsw => {
                        number(out, b"M", v.m);
                        number(out, b"ef_construction", v.ef_build);
                        number(out, b"ef_runtime", v.ef_search);
                        if v.training.is_some() {
                            pair(out, b"compression", b"SQ8");
                        }
                    }
                    Algorithm::Vamana => {
                        number(out, b"graph_max_degree", v.m);
                        number(out, b"construction_window_size", v.ef_build);
                        pair(
                            out,
                            b"compression",
                            if v.training.is_some() {
                                b"GlobalSQ8"
                            } else {
                                b"NO_COMPRESSION"
                            },
                        );
                    }
                }
                if let Some(n) = v.training {
                    number(out, b"training_threshold", n);
                }
            }
        }
        if modern {
            simple(out, b"flags");
            header(out, b'*', flags.len());
        }
        for flag in flags {
            simple(out, flag);
        }
    }
    number(out, b"num_docs", stats.documents);
    counter(out, b"max_doc_id", stats.max_document_id);
    number(out, b"num_terms", stats.terms);
    number(out, b"num_records", stats.records);
    number(
        out,
        b"total_inverted_index_blocks",
        stats.posting_containers,
    );
    for (name, bytes) in [
        (b"inverted_sz_mb".as_slice(), stats.inverted_bytes),
        (b"vector_index_sz_mb", stats.vector_bytes),
        (b"doc_table_size_mb", stats.document_bytes),
        (b"sortable_values_size_mb", 0),
        (b"key_table_size_mb", stats.key_bytes),
        (b"tag_overhead_sz_mb", stats.tag_bytes),
        (b"text_overhead_sz_mb", stats.text_bytes),
        (b"total_index_memory_sz_mb", stats.memory_bytes()),
        (b"geoshapes_sz_mb", stats.geometry_bytes),
        (b"offset_vectors_sz_mb", 0),
    ] {
        simple(out, name);
        floating(out, modern, bytes as f64 / (1024. * 1024.));
    }
    for (name, value) in [
        (
            b"bytes_per_record_avg".as_slice(),
            stats.inverted_bytes as f64 / stats.records as f64,
        ),
        (
            b"records_per_doc_avg",
            stats.records as f64 / stats.documents as f64,
        ),
        // Positions are reconstructed from the committed projection on demand;
        // no persistent offset vectors or separate sort-value allocation exists.
        (b"offsets_per_term_avg", 0. / stats.terms as f64),
        (b"offset_bits_per_record_avg", 0. / stats.records as f64),
        (
            b"total_indexing_time",
            stats.indexing_time.as_secs_f64() * 1000.,
        ),
    ] {
        simple(out, name);
        floating(out, modern, value);
    }
    counter(out, b"hash_indexing_failures", index.index_errors().count);
    number(out, b"indexing", 0);
    simple(out, b"percent_indexed");
    floating(out, modern, 1.);
    counter(out, b"number_of_uses", stats.queries);
    counter(out, b"number_of_admin_ops", stats.admin);
    number(out, b"cleaning", 0);
    simple(out, b"gc_stats");
    map(out, modern, 7);
    for (name, value) in [
        (b"bytes_collected".as_slice(), 0.),
        (b"total_ms_run", 0.),
        (b"total_cycles", 0.),
        (b"average_cycle_time_ms", f64::NAN),
        (b"last_run_time_ms", 0.),
        (b"gc_numeric_trees_missed", 0.),
        (b"gc_blocks_denied", 0.),
    ] {
        simple(out, name);
        floating(out, modern, value);
    }
    simple(out, b"cursor_stats");
    map(out, modern, 5);
    number(out, b"global_idle", context.global_cursors);
    number(out, b"global_total", context.global_cursors);
    number(out, b"index_capacity", context.cursor_limit);
    number(out, b"index_total", context.index_cursors);
    number(out, b"index_total_internal", 0);
    simple(out, b"dialect_stats");
    map(out, modern, 4);
    for (i, name) in [b"dialect_1", b"dialect_2", b"dialect_3", b"dialect_4"]
        .iter()
        .enumerate()
    {
        number(out, *name, usize::from(stats.dialects & (1 << i) != 0));
    }
    simple(out, b"Index Errors");
    errors(out, modern, Some(index.index_errors()), true);
    simple(out, b"field statistics");
    header(out, b'*', schema.fields.len());
    for (i, field) in schema.fields.iter().enumerate() {
        let vector = matches!(field.kind, FieldKind::Vector(_));
        map(out, modern, 3 + usize::from(vector) * 4);
        pair(out, b"identifier", &field.source);
        pair(out, b"attribute", &field.name);
        simple(out, b"Index Errors");
        errors(out, modern, index.field_errors(i), false);
        if vector {
            let vector = stats.vectors.get(&i);
            number(out, b"memory", vector.map_or(0, |vector| vector.bytes));
            number(out, b"marked_deleted", 0);
            counter(
                out,
                b"direct_hnsw_insertions",
                vector.map_or(0, |vector| vector.insertions),
            );
            number(out, b"flat_buffer_size", 0);
        }
    }
    if custom_stopwords {
        simple(out, b"stopwords_list");
        let words = index.stopwords();
        header(out, b'*', words.len());
        for word in words {
            bulk(out, Some(word));
        }
    }
}

#[cfg(feature = "lua")]
#[derive(Debug)]
pub(crate) enum InfoToken {
    Aggregate(u8, usize),
    Text(u8, std::ops::Range<usize>),
    Integer(i64),
}

/// Bounded native diagnostic events; one byte arena, no RESP framing or
/// per-node allocations. The function worker can take ownership directly.
#[cfg(feature = "lua")]
#[derive(Default)]
pub(crate) struct InfoPage {
    pub(crate) tokens: Vec<InfoToken>,
    pub(crate) bytes: Vec<u8>,
    bound: usize,
    exceeded: bool,
}

#[cfg(feature = "lua")]
impl InfoPage {
    fn reserve(&mut self, bytes: usize) -> bool {
        let Some(bound) = self
            .bound
            .checked_add(bytes)
            .and_then(|n| n.checked_add(32))
        else {
            self.exceeded = true;
            return false;
        };
        if self.exceeded
            || bound > crate::script_budget::SCRIPT_FRAME_BYTES
            || self.tokens.len() >= crate::script_budget::SCRIPT_COLLECTION_WORK
        {
            self.exceeded = true;
            return false;
        }
        self.bound = bound;
        true
    }
    pub(super) fn finish(self) -> std::io::Result<Self> {
        if self.exceeded {
            return Err(super::invalid(
                "ERR script search diagnostic reply exceeds budget",
            ));
        }
        Ok(self)
    }
    pub(crate) fn bound(&self) -> usize {
        self.bound
    }
    pub(crate) fn append(&self, out: &mut Vec<u8>) {
        for token in &self.tokens {
            match token {
                InfoToken::Aggregate(kind, count) => out.aggregate(*kind, *count),
                InfoToken::Text(kind, range) => out.text(*kind, &self.bytes[range.clone()]),
                InfoToken::Integer(n) => out.integer(*n),
            }
        }
    }
}

#[cfg(feature = "lua")]
impl Sink for InfoPage {
    fn aggregate(&mut self, kind: u8, count: usize) {
        if count > crate::script_budget::SCRIPT_ITEMS {
            self.exceeded = true;
        }
        if self.reserve(0) {
            self.tokens.push(InfoToken::Aggregate(kind, count));
        }
    }
    fn text(&mut self, kind: u8, value: &[u8]) {
        if !self.reserve(value.len()) {
            return;
        }
        let start = self.bytes.len();
        self.bytes.extend(value.iter().map(|&c| {
            if kind == b'+' && matches!(c, b'\r' | b'\n') {
                b' '
            } else {
                c
            }
        }));
        self.tokens
            .push(InfoToken::Text(kind, start..self.bytes.len()));
    }
    fn integer(&mut self, n: i64) {
        if self.reserve(0) {
            self.tokens.push(InfoToken::Integer(n));
        }
    }
}

#[cfg(feature = "lua")]
pub(super) fn bounded_page(
    index: &SearchIndex,
    name: &[u8],
    context: Context,
    version: RespVersion,
) -> std::io::Result<InfoPage> {
    let stats = index.statistics_bounded(crate::script_budget::SCRIPT_COLLECTION_WORK)?;
    let mut page = InfoPage::default();
    project(index, name, context, version, &stats, &mut page);
    page.finish()
}
