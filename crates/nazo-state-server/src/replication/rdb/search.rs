//! Redis Search RAM index definitions. Ordinary RDBs rebuild postings from DB 0;
//! native WAL document identities and calibrated graphs are deliberately absent.
use super::{Image, len, length, string, string_out, take};
use nazo_state::{
    Change, EntryRef, TransactionEdit, TransactionRead, TransactionVisitor,
    native::search::{
        Algorithm, Coordinates, DocumentKind, Field, FieldKind, FieldOptions, Filter, IndexOptions,
        Metric, Precision, Schema, SearchIndex, VectorField, default_stopwords, order,
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    time::Instant,
};

const INDEX: u64 = 0x7edf_e29d_d7b1_d01d; // ft_index0, encoding 29
const DICTIONARY: u64 = 0xb1c7_6dca_97b4_d001; // scdtype00, encoding 1
const LANGUAGES: &[&str] = &[
    "english",
    "arabic",
    "basque",
    "catalan",
    "chinese",
    "danish",
    "dutch",
    "finnish",
    "french",
    "german",
    "greek",
    "hindi",
    "hungarian",
    "italian",
    "indonesian",
    "irish",
    "lithuanian",
    "nepali",
    "norwegian",
    "portuguese",
    "romanian",
    "russian",
    "spanish",
    "swedish",
    "tamil",
    "turkish",
    "armenian",
    "serbian",
    "yiddish",
    "tagalog",
    "malay",
];
type Aliases = Vec<(Vec<u8>, Vec<u8>)>;
type Dictionaries = Vec<(Vec<u8>, BTreeSet<Vec<u8>>)>;

#[derive(Default, serde::Deserialize, serde::Serialize)]
pub(crate) struct Stored(
    pub(crate) Vec<(Vec<u8>, Schema)>,
    pub(crate) Aliases,
    pub(crate) Dictionaries,
    #[serde(default)] u64,
);

impl Stored {
    pub(crate) fn parse(raw: &[u8]) -> io::Result<Self> {
        let value: Self = serde_json::from_slice(raw).map_err(io::Error::other)?;
        let mut names = BTreeSet::new();
        for (name, schema) in &value.0 {
            if !names.insert(name.as_slice()) {
                return Err(io::Error::other("duplicate Search index"));
            }
            SearchIndex::new(schema.clone())?;
        }
        let mut aliases = BTreeSet::new();
        for (alias, name) in &value.1 {
            if !names.contains(name.as_slice())
                || names.contains(alias.as_slice())
                || !aliases.insert(alias.as_slice())
            {
                return Err(io::Error::other("invalid Search alias"));
            }
        }
        let mut dictionaries = BTreeSet::new();
        if value
            .2
            .iter()
            .any(|(name, words)| words.is_empty() || !dictionaries.insert(name.as_slice()))
        {
            return Err(io::Error::other("invalid Search dictionary"));
        }
        Ok(value)
    }
}

pub(crate) fn metadata(key: &[u8]) -> bool {
    order::flushes(None, key)
}

fn opcode(input: &mut &[u8], expected: usize) -> Result<(), String> {
    if length(input)? == expected {
        Ok(())
    } else {
        Err("Unexpected Search RDB opcode".into())
    }
}
fn unsigned(input: &mut &[u8]) -> Result<u64, String> {
    opcode(input, 2)?;
    Ok(length(input)? as u64)
}
fn number(input: &mut &[u8]) -> Result<f64, String> {
    let value = raw_number(input)?;
    if value.is_finite() {
        Ok(value)
    } else {
        Err("Non-finite Search RDB option".into())
    }
}
fn raw_number(input: &mut &[u8]) -> Result<f64, String> {
    opcode(input, 4)?;
    Ok(f64::from_le_bytes(take(input, 8)?.try_into().unwrap()))
}
fn bytes(input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    opcode(input, 5)?;
    string(input, budget)
}
fn text(input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let mut text = bytes(input, budget)?;
    if text.pop() != Some(0) || text.contains(&0) {
        return Err("Invalid terminated Search RDB string".into());
    }
    Ok(text)
}
fn count(input: &mut &[u8], maximum: usize) -> Result<usize, String> {
    let value = usize::try_from(unsigned(input)?).map_err(|e| e.to_string())?;
    if value > maximum || value > input.len() / 2 {
        return Err("Search RDB collection exceeds limit".into());
    }
    Ok(value)
}
fn flag(input: &mut &[u8]) -> Result<bool, String> {
    match unsigned(input)? {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err("Invalid Search RDB boolean".into()),
    }
}
fn put_unsigned(out: &mut Vec<u8>, value: u64) {
    len(out, 2);
    len(out, value);
}
fn put_number(out: &mut Vec<u8>, value: f64) {
    len(out, 4);
    out.extend_from_slice(&value.to_le_bytes());
}
fn put_bytes(out: &mut Vec<u8>, value: &[u8]) {
    len(out, 5);
    string_out(out, value);
}
fn put_text(out: &mut Vec<u8>, value: &[u8]) -> io::Result<()> {
    if value.contains(&0) {
        return Err(io::Error::other("Search RDB text contains a NUL"));
    }
    len(out, 5);
    len(out, value.len() as u64 + 1);
    out.extend_from_slice(value);
    out.push(0);
    Ok(())
}

fn vector(input: &mut &[u8]) -> Result<(VectorField, bool), String> {
    let blob_size = unsigned(input)?;
    let algorithm = unsigned(input)?;
    let (algorithm, tuning) = match algorithm {
        0 => (Algorithm::Flat, 0),
        2 => {
            let primary = unsigned(input)?;
            let tuning = unsigned(input)?;
            match primary {
                1 => (Algorithm::Hnsw, tuning),
                3 => (Algorithm::Vamana, tuning),
                _ => return Err("Unsupported Search vector backend".into()),
            }
        }
        _ => return Err("Unsupported Search vector algorithm".into()),
    };
    let (precision, width) = match unsigned(input)? {
        0 => (Precision::Float32, 4),
        1 => (Precision::Float64, 8),
        2 => (Precision::BFloat16, 2),
        3 => (Precision::Float16, 2),
        4 => (Precision::Int8, 1),
        5 => (Precision::Uint8, 1),
        _ => return Err("Unsupported Search vector precision".into()),
    };
    let dim = usize::try_from(unsigned(input)?).map_err(|e| e.to_string())?;
    if dim.checked_mul(width).map(|n| n as u64) != Some(blob_size) {
        return Err("Invalid Search vector blob size".into());
    }
    let metric = match unsigned(input)? {
        0 => Metric::L2,
        1 => Metric::Ip,
        2 => Metric::Cosine,
        _ => return Err("Invalid Search vector metric".into()),
    };
    let multi = flag(input)?;
    let mut field = VectorField {
        algorithm,
        metric,
        precision,
        dim,
        m: 16,
        ef_build: 200,
        ef_search: 10,
        training: None,
    };
    match algorithm {
        Algorithm::Flat => {}
        Algorithm::Hnsw => {
            field.m = unsigned(input)?
                .try_into()
                .map_err(|_| "Invalid Search M")?;
            field.ef_build = unsigned(input)?
                .try_into()
                .map_err(|_| "Invalid Search EF_CONSTRUCTION")?;
            field.ef_search = unsigned(input)?
                .try_into()
                .map_err(|_| "Invalid Search EF_RUNTIME")?;
            if number(input)? != 0. || tuning != 0 {
                return Err("Unsupported Search HNSW runtime policy".into());
            }
            let quantization = unsigned(input)?;
            let training = unsigned(input)?;
            match (quantization, training) {
                (0, 0) => {}
                (1, 1..=1_000_000) => field.training = Some(training as usize),
                _ => return Err("Unsupported Search HNSW quantization".into()),
            }
            // RERANK affects the disk-backed implementation; this codec accepts
            // only ordinary RAM RDBs, whose search graph is rebuilt.
            flag(input)?;
        }
        Algorithm::Vamana => {
            let compression = unsigned(input)?;
            field.m = unsigned(input)?
                .try_into()
                .map_err(|_| "Invalid Search graph degree")?;
            field.ef_build = unsigned(input)?
                .try_into()
                .map_err(|_| "Invalid Search construction window")?;
            let reduced_dim = unsigned(input)?;
            let search_window = unsigned(input)?;
            field.ef_search = if search_window == 0 {
                10
            } else {
                search_window
                    .try_into()
                    .map_err(|_| "Invalid Search search window")?
            };
            if compression != 0 || tuning != 0 || reduced_dim != 0 || number(input)? != 0. {
                return Err("Unsupported Search SVS compression or runtime policy".into());
            }
        }
    }
    Ok((field, multi))
}

fn save_vector(out: &mut Vec<u8>, field: VectorField, json: bool) -> io::Result<()> {
    let (precision, width) = match field.precision {
        Precision::Float32 => (0, 4),
        Precision::Float64 => (1, 8),
        Precision::BFloat16 => (2, 2),
        Precision::Float16 => (3, 2),
        Precision::Int8 => (4, 1),
        Precision::Uint8 => (5, 1),
    };
    put_unsigned(
        out,
        field
            .dim
            .checked_mul(width)
            .ok_or_else(|| io::Error::other("Search vector size overflow"))? as u64,
    );
    if field.algorithm == Algorithm::Flat {
        put_unsigned(out, 0);
    } else {
        put_unsigned(out, 2);
        put_unsigned(
            out,
            if field.algorithm == Algorithm::Hnsw {
                1
            } else {
                3
            },
        );
        if field.algorithm == Algorithm::Vamana && field.training.is_some() {
            return Err(io::Error::other(
                "Search SVS compression RDB export is unavailable",
            ));
        }
        put_unsigned(out, 0);
    }
    for value in [
        precision,
        field.dim as u64,
        match field.metric {
            Metric::L2 => 0,
            Metric::Ip => 1,
            Metric::Cosine => 2,
        },
        u64::from(json),
    ] {
        put_unsigned(out, value);
    }
    if field.algorithm != Algorithm::Flat {
        if field.algorithm == Algorithm::Vamana {
            put_unsigned(out, 0);
        }
        put_unsigned(out, field.m as u64);
        put_unsigned(out, field.ef_build as u64);
        if field.algorithm == Algorithm::Vamana {
            put_unsigned(out, 0);
        }
        put_unsigned(out, field.ef_search as u64);
        put_number(out, 0.);
        if field.algorithm == Algorithm::Hnsw {
            put_unsigned(out, u64::from(field.training.is_some()));
            put_unsigned(out, field.training.unwrap_or_default() as u64);
            put_unsigned(out, 0);
        }
    }
    Ok(())
}

fn schema(input: &mut &[u8], budget: &mut usize) -> Result<(Schema, Vec<Vec<u8>>), String> {
    let identity = text(input, budget)?;
    let flags = unsigned(input)?;
    // Storage/cache flags do not serialize document data. Unsupported semantic
    // options fail the whole import before any existing keyspace is replaced.
    const FLAGS: u64 = 0x53
        | 0x04
        | 0x08
        | 0x20
        | 0x80
        | 0x100
        | 0x200
        | 0x400
        | 0x800
        | 0x1000
        | 0x4000
        | 0x8000
        | 0x20000
        | 0x40000 // Index_HasGeometry; shape data is rebuilt from documents.
        | 0x80000;
    if flags & !FLAGS != 0 {
        return Err("Unsupported Search index RDB options".into());
    }
    let field_count = count(input, 1024)?;
    let mut fields = Vec::new();
    let mut multis = Vec::new();
    let mut sortable = 0;
    for _ in 0..field_count {
        let name = text(input, budget)?;
        let has_alias = flag(input)?;
        let source = if has_alias {
            text(input, budget)?
        } else {
            name.clone()
        };
        let kind = unsigned(input)?;
        let bits = unsigned(input)?;
        if bits & !0x3af != 0 {
            return Err("Unsupported Search field RDB options".into());
        }
        let sort = unsigned(input)?;
        let mut options = FieldOptions {
            has_alias,
            undefined_order: bits & 0x80 != 0,
            sortable: bits & 1 != 0,
            nostem: bits & 2 != 0,
            noindex: bits & 4 != 0,
            unnormalized: bits & 0x20 != 0,
            index_empty: bits & 0x100 != 0,
            index_missing: bits & 0x200 != 0,
            // Redis persists only the Double Metaphone enable bit, not the
            // accepted language spelling used by FT.CREATE.
            phonetic: bits & 8 != 0,
            ..Default::default()
        };
        if options.sortable {
            if sort != sortable {
                return Err("Invalid Search sortable field ordinal".into());
            }
            sortable += 1;
        } else if sort != u64::MAX {
            return Err("Invalid Search field ordinal".into());
        }
        let kind = match kind {
            1 => {
                unsigned(input)?;
                options.weight = number(input)?;
                if options.weight < 0. {
                    return Err("Invalid Search text weight".into());
                }
                FieldKind::Text
            }
            2 => FieldKind::Numeric,
            4 => FieldKind::Geo,
            8 => {
                let tag_flags = unsigned(input)?;
                if tag_flags & !7 != 0 || tag_flags & 6 != 6 {
                    return Err("Unsupported Search tag RDB options".into());
                }
                options.case_sensitive = tag_flags & 1 != 0;
                let separator = bytes(input, budget)?;
                if separator.len() != 1 {
                    return Err("Invalid Search tag separator".into());
                }
                FieldKind::Tag(separator[0])
            }
            16 => {
                let (field, multi) = vector(input)?;
                multis.push(multi);
                FieldKind::Vector(field)
            }
            32 => FieldKind::GeoShape(match unsigned(input)? {
                0 => Coordinates::Flat,
                1 => Coordinates::Spherical,
                _ => return Err("Invalid Search geometry coordinate system".into()),
            }),
            _ => return Err("Unsupported Search RDB field type".into()),
        };
        fields.push(Field {
            name,
            source,
            kind,
            options,
        });
    }
    let source = match text(input, budget)?.as_slice() {
        b"HASH" => DocumentKind::Hash,
        b"JSON" => DocumentKind::Json,
        _ => return Err("Invalid Search document type".into()),
    };
    if multis
        .iter()
        .any(|multi| *multi != (source == DocumentKind::Json))
    {
        return Err("Unsupported Search vector multiplicity".into());
    }
    let prefix_count = count(input, 65536)?;
    let prefixes = (0..prefix_count)
        .map(|_| text(input, budget))
        .collect::<Result<_, _>>()?;
    let mut optional_text = || -> Result<Option<Vec<u8>>, String> {
        flag(input)?.then(|| text(input, budget)).transpose()
    };
    let filter = optional_text()?
        .map(Filter::new)
        .transpose()
        .map_err(|e| e.to_string())?;
    let language_field = optional_text()?;
    let score_field = optional_text()?;
    let payload_field = optional_text()?;
    let default_score = raw_number(input)?.to_bits();
    let language = LANGUAGES
        .get(unsigned(input)? as usize)
        .ok_or("Invalid Search language")?
        .to_string();
    if flag(input)? {
        return Err("Unsupported Search INDEXALL rule".into());
    }
    let stopwords = if flags & 8 != 0 {
        let words = count(input, 65536)?;
        (0..words)
            .map(|_| bytes(input, budget))
            .collect::<Result<_, _>>()?
    } else {
        default_stopwords()
    };
    let mut synonyms = BTreeMap::<Vec<u8>, Vec<Vec<u8>>>::new();
    if flags & 0x100 != 0 {
        let words = count(input, 65536)?;
        let mut associations = 0usize;
        for _ in 0..words {
            let word = text(input, budget)?;
            let groups = count(input, 4096)?;
            associations = associations
                .checked_add(groups)
                .ok_or("Search synonym overflow")?;
            if associations > 65536 {
                return Err("Search synonyms exceed limit".into());
            }
            for _ in 0..groups {
                synonyms
                    .entry(text(input, budget)?)
                    .or_default()
                    .push(word.clone());
            }
        }
    }
    let timeout = unsigned(input)? as i64;
    if flags & 0x200 != 0 && timeout % 1000 != 0 {
        return Err("Non-integral temporary Search index timeout".into());
    }
    let aliases = count(input, 65536)?;
    let aliases = (0..aliases)
        .map(|_| text(input, budget))
        .collect::<Result<_, _>>()?;
    let schema = Schema {
        options: IndexOptions {
            default_score,
            filter,
            language_field,
            score_field,
            payload_field,
            temporary_seconds: (flags & 0x200 != 0).then_some(timeout / 1000),
            no_offsets: flags & 0x41 == 0,
            no_fields: flags & 2 == 0,
            no_frequencies: flags & 0x10 == 0,
            no_highlight: flags & 0x40 == 0,
            max_text_fields: flags & 0x80 != 0,
            skip_initial_scan: flags & 0x1000 != 0,
            custom_stopwords: flags & 8 != 0,
        },
        identity,
        incarnation: 0,
        language,
        stopwords,
        models: Default::default(),
        synonyms: synonyms.into_iter().collect(),
        source,
        prefixes,
        fields,
    };
    SearchIndex::new(schema.clone()).map_err(|e| e.to_string())?;
    Ok((schema, aliases))
}

fn save_schema(
    out: &mut Vec<u8>,
    name: &[u8],
    schema: &Schema,
    aliases: &Aliases,
) -> io::Result<()> {
    put_text(out, name)?;
    let custom = schema.options.custom_stopwords || schema.stopwords != default_stopwords();
    let mut flags = 0x53;
    let options = &schema.options;
    if options.no_offsets {
        flags &= !0x41;
    }
    if options.no_fields {
        flags &= !2;
    }
    if options.no_frequencies {
        flags &= !0x10;
    }
    if options.no_highlight {
        flags &= !0x40;
    }
    if options.max_text_fields {
        flags |= 0x80;
    }
    if options.temporary_seconds.is_some() {
        flags |= 0x200;
    }
    if options.skip_initial_scan {
        flags |= 0x1000;
    }
    if schema.fields.iter().any(|field| field.options.phonetic) {
        flags |= 0x400;
    }
    if custom {
        flags |= 8;
    }
    if !schema.synonyms.is_empty() {
        flags |= 0x100;
    }
    if schema
        .fields
        .iter()
        .any(|field| field.options.has_alias || field.name != field.source)
    {
        flags |= 0x4000;
    }
    if schema
        .fields
        .iter()
        .any(|field| field.options.undefined_order)
    {
        flags |= 0x20000;
    }
    if schema
        .fields
        .iter()
        .any(|field| matches!(field.kind, FieldKind::Vector(_)))
    {
        flags |= 0x8000;
    }
    if schema
        .fields
        .iter()
        .any(|field| matches!(field.kind, FieldKind::GeoShape(_)))
    {
        flags |= 0x40000;
    }
    if schema.fields.iter().any(|field| {
        matches!(field.kind, FieldKind::Text | FieldKind::Tag(_)) && !field.options.index_empty
    }) {
        flags |= 0x80000;
    }
    if schema
        .fields
        .iter()
        .filter(|field| matches!(field.kind, FieldKind::Text))
        .count()
        > 32
    {
        flags |= 0x80;
    }
    put_unsigned(out, flags);
    put_unsigned(out, schema.fields.len() as u64);
    let mut sort = 0;
    let mut text_id = 0;
    for field in &schema.fields {
        put_text(out, &field.name)?;
        let has_alias = field.options.has_alias || field.name != field.source;
        put_unsigned(out, u64::from(has_alias));
        if has_alias {
            put_text(out, &field.source)?;
        }
        put_unsigned(
            out,
            match field.kind {
                FieldKind::Text => 1,
                FieldKind::Numeric => 2,
                FieldKind::Geo => 4,
                FieldKind::Tag(_) => 8,
                FieldKind::Vector(_) => 16,
                FieldKind::GeoShape(_) => 32,
            },
        );
        let options = &field.options;
        put_unsigned(
            out,
            u64::from(options.sortable)
                | u64::from(options.nostem) << 1
                | u64::from(options.noindex) << 2
                | u64::from(options.phonetic) << 3
                | u64::from(options.unnormalized) << 5
                | u64::from(options.undefined_order) << 7
                | u64::from(options.index_empty) << 8
                | u64::from(options.index_missing) << 9,
        );
        if options.sortable {
            put_unsigned(out, sort);
            sort += 1;
        } else {
            put_unsigned(out, u64::MAX);
        }
        match field.kind {
            FieldKind::Text => {
                put_unsigned(out, text_id);
                text_id += 1;
                put_number(out, options.weight);
            }
            FieldKind::Tag(separator) => {
                put_unsigned(out, 6 | u64::from(options.case_sensitive));
                put_bytes(out, &[separator]);
            }
            FieldKind::Vector(field) => {
                save_vector(out, field, schema.source == DocumentKind::Json)?
            }
            FieldKind::GeoShape(coordinates) => put_unsigned(
                out,
                match coordinates {
                    Coordinates::Flat => 0,
                    Coordinates::Spherical => 1,
                },
            ),
            FieldKind::Numeric | FieldKind::Geo => {}
        }
    }
    put_text(
        out,
        if schema.source == DocumentKind::Hash {
            b"HASH"
        } else {
            b"JSON"
        },
    )?;
    put_unsigned(out, schema.prefixes.len() as u64);
    for prefix in &schema.prefixes {
        put_text(out, prefix)?;
    }
    for value in [
        options.filter.as_ref().map(Filter::source),
        options.language_field.as_deref(),
        options.score_field.as_deref(),
        options.payload_field.as_deref(),
    ] {
        put_unsigned(out, u64::from(value.is_some()));
        if let Some(value) = value {
            put_text(out, value)?;
        }
    }
    put_number(out, f64::from_bits(options.default_score));
    put_unsigned(
        out,
        LANGUAGES
            .iter()
            .position(|language| schema.language.eq_ignore_ascii_case(language))
            .ok_or_else(|| io::Error::other("Invalid Search language"))? as u64,
    );
    put_unsigned(out, 0);
    if custom {
        put_unsigned(out, schema.stopwords.len() as u64);
        for word in &schema.stopwords {
            put_bytes(out, word);
        }
    }
    if !schema.synonyms.is_empty() {
        let mut words = BTreeMap::<&[u8], Vec<&[u8]>>::new();
        for (group, terms) in &schema.synonyms {
            for term in terms {
                words.entry(term).or_default().push(group);
            }
        }
        put_unsigned(out, words.len() as u64);
        for (word, groups) in words {
            put_text(out, word)?;
            put_unsigned(out, groups.len() as u64);
            for group in groups {
                put_text(out, group)?;
            }
        }
    }
    let timeout = options
        .temporary_seconds
        .map_or(Some(-1000), |seconds| seconds.checked_mul(1000))
        .ok_or_else(|| io::Error::other("temporary Search index timeout overflow"))?;
    put_unsigned(out, timeout as u64);
    put_unsigned(
        out,
        aliases.iter().filter(|(_, target)| target == name).count() as u64,
    );
    for (alias, _) in aliases.iter().filter(|(_, target)| target == name) {
        put_text(out, alias)?;
    }
    Ok(())
}

fn begin(out: &mut Vec<u8>, identity: u64, when: u64) {
    out.push(247);
    len(out, identity);
    put_unsigned(out, when);
}
pub(crate) fn before(raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let stored = Stored::parse(raw)?;
    if !stored.0.is_empty() {
        begin(out, INDEX, 1);
        put_unsigned(out, stored.0.len() as u64);
        for (name, schema) in &stored.0 {
            save_schema(out, name, schema, &stored.1)?;
        }
        len(out, 0);
    }
    Ok(())
}
pub(crate) fn after(raw: &[u8], out: &mut Vec<u8>) -> io::Result<()> {
    let stored = Stored::parse(raw)?;
    if !stored.2.is_empty() {
        begin(out, DICTIONARY, 2);
        put_unsigned(out, stored.2.len() as u64);
        for (name, words) in &stored.2 {
            put_text(out, name)?;
            put_unsigned(out, words.len() as u64);
            for word in words {
                put_text(out, word)?;
                put_number(out, 1.);
            }
        }
        len(out, 0);
    }
    Ok(())
}

#[derive(Default)]
pub(super) struct Snapshot {
    stored: Stored,
    indices_seen: bool,
    dictionaries_seen: bool,
}
impl Snapshot {
    pub(super) fn load(
        &mut self,
        id: u64,
        input: &mut &[u8],
        budget: &mut usize,
    ) -> Result<(), String> {
        let when = unsigned(input)?;
        if id >> 10 == INDEX >> 10 {
            if id != INDEX || when != 1 || self.indices_seen {
                return Err("Unsupported or duplicate Search index AUX record".into());
            }
            self.indices_seen = true;
            let indices = count(input, 65536)?;
            for _ in 0..indices {
                let (schema, aliases) = schema(input, budget)?;
                let name = schema.identity.clone();
                self.stored
                    .1
                    .extend(aliases.into_iter().map(|alias| (alias, name.clone())));
                self.stored.0.push((name, schema));
            }
        } else if id >> 10 == DICTIONARY >> 10 {
            if id != DICTIONARY || !matches!(when, 1 | 2) || when == 2 && self.dictionaries_seen {
                return Err("Unsupported or duplicate Search dictionary AUX record".into());
            }
            if when == 2 {
                self.dictionaries_seen = true;
                let dictionaries = count(input, 65536)?;
                for _ in 0..dictionaries {
                    let name = text(input, budget)?;
                    let count = count(input, 1_000_000)?;
                    let mut words = BTreeSet::new();
                    for _ in 0..count {
                        let word = text(input, budget)?;
                        if number(input)? != 1. || !words.insert(word) {
                            return Err("Invalid Search dictionary word".into());
                        }
                    }
                    self.stored.2.push((name, words));
                }
            }
        } else {
            return Err("Unsupported Redis module AUX data type".into());
        }
        opcode(input, 0)
    }

    pub(super) fn finish(mut self, image: &mut Image) -> Result<(), String> {
        if !self.indices_seen && !self.dictionaries_seen {
            return Ok(());
        }
        self.stored.3 = crate::search::new_identity().map_err(|e| e.to_string())?;
        for (_, schema) in &mut self.stored.0 {
            schema.incarnation = crate::search::new_identity().map_err(|e| e.to_string())?;
        }
        let raw = serde_json::to_vec(&self.stored).map_err(|e| e.to_string())?;
        if raw.len() > crate::limits::MAX_BULK {
            return Err("Search RDB catalog exceeds limit".into());
        }
        Stored::parse(&raw).map_err(|e| e.to_string())?;
        let read = Loaded {
            image,
            now: Instant::now(),
        };
        let changes = order::catalog_changes(&read, Some(&raw), Default::default())
            .map_err(|e| e.to_string())?;
        for (key, edit) in changes {
            if let TransactionEdit::Value(value) = edit {
                image.insert(key, value);
            } else {
                return Err("Invalid rebuilt Search metadata edit".into());
            }
        }
        Ok(())
    }
}

struct Loaded<'a> {
    image: &'a Image,
    now: Instant,
}
impl TransactionRead for Loaded<'_> {
    fn entry(&self, key: &[u8]) -> Option<EntryRef<'_, [u8]>> {
        if let Some(Change::Put { value, expires_at }) = self.image.get(key)
            && expires_at.is_none_or(|at| at > self.now)
        {
            Some(EntryRef {
                allocated_bytes: 0,
                access: None,
                access_word: 0,
                no_evict: false,
                value,
                expires_at: *expires_at,
            })
        } else {
            None
        }
    }
    fn command_time(&self) -> Instant {
        self.now
    }
    fn visit_stored_keys(
        &self,
        visitor: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        for (key, change) in self.image {
            if matches!(change, Change::Put { .. }) {
                visitor(key)?;
            }
        }
        Ok(())
    }
    fn visit(&self, visitor: &mut TransactionVisitor<'_>) -> io::Result<()> {
        for key in self.image.keys() {
            if let Some(entry) = self.entry(key) {
                visitor(key, entry)?;
            }
        }
        Ok(())
    }
}
