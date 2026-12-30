//! Persist the indexed columns independently from the value currently bound to
//! a Redis key. Key metadata can move without a reindex notification; retaining
//! these columns is what keeps the actual posting facts stable in that case.
use super::{DocumentKind, DocumentPath, FieldKind, IndexingOptions, Schema, invalid, json, text};
use serde_json::Value;
use std::{collections::BTreeMap, io};

const MAGIC: &[u8] = b"FP\x03";
pub(super) const SYNONYMS: usize = u32::MAX as usize;
pub(super) const METADATA: usize = SYNONYMS - 1;
const MAX: usize = 8 * 1024 * 1024;

/// These values came from a stored document, not fresh client input. Applying
/// the client JSON parser again can round an already represented f64 by one ULP.
pub(super) fn json_values(raw: &[u8]) -> io::Result<Vec<Value>> {
    match json::json_read_serialized(raw)? {
        Value::Array(values) => Ok(values),
        _ => Err(corrupt()),
    }
}

pub(super) struct Column<'a> {
    pub index: usize,
    pub value: &'a [u8],
    pub expires: Option<u64>,
}

pub(super) struct Metadata<'a> {
    pub admitted: bool,
    pub score: f64,
    pub language: Option<&'a str>,
    pub payload: Option<&'a [u8]>,
}
impl Metadata<'_> {
    fn new(score: f64) -> Self {
        Self {
            admitted: true,
            score,
            language: None,
            payload: None,
        }
    }

    fn matches(&self, other: &Self) -> bool {
        self.admitted == other.admitted
            && (self.score as f32).to_bits() == (other.score as f32).to_bits()
            && self.language == other.language
            && self.payload == other.payload
    }

    fn append_if_needed(&self, out: &mut Vec<u8>) -> io::Result<()> {
        if !self.matches(&Self::new(1.)) {
            self.append(out)?;
        }
        Ok(())
    }
    fn append(&self, out: &mut Vec<u8>) -> io::Result<()> {
        let language = self.language.unwrap_or_default().as_bytes();
        let payload = self.payload.unwrap_or_default();
        let mut value = Vec::with_capacity(13 + language.len() + payload.len());
        value.push(u8::from(self.admitted) | (u8::from(self.payload.is_some()) << 1));
        value.extend_from_slice(&(self.score as f32).to_bits().to_le_bytes());
        value.extend_from_slice(&(language.len() as u32).to_le_bytes());
        value.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        value.extend_from_slice(language);
        value.extend_from_slice(payload);
        append(out, METADATA, &value, None)
    }
}
pub(super) fn document_metadata<'a>(columns: &[Column<'a>]) -> io::Result<Option<Metadata<'a>>> {
    columns
        .iter()
        .find(|column| column.index == METADATA)
        .map(|column| metadata(column.value))
        .transpose()
}
pub(super) fn language(
    metadata: Option<&Metadata<'_>>,
    default: text::Language,
) -> io::Result<text::Language> {
    metadata
        .and_then(|m| m.language)
        .map(text::stemmer)
        .transpose()
        .map(|lang| lang.unwrap_or(default))
}
pub(super) fn metadata(value: &[u8]) -> io::Result<Metadata<'_>> {
    let (header, tail) = value.split_first_chunk::<13>().ok_or_else(corrupt)?;
    if header[0] & !3 != 0 {
        return Err(corrupt());
    }
    let language_len = u32::from_le_bytes(header[5..9].try_into().unwrap()) as usize;
    let payload_len = u32::from_le_bytes(header[9..13].try_into().unwrap()) as usize;
    if language_len.checked_add(payload_len) != Some(tail.len()) {
        return Err(corrupt());
    }
    let (language, payload) = tail.split_at(language_len);
    let language = if language.is_empty() {
        None
    } else {
        Some(std::str::from_utf8(language).map_err(|_| corrupt())?)
    };
    Ok(Metadata {
        admitted: header[0] & 1 != 0,
        score: f64::from(f32::from_bits(u32::from_le_bytes(
            header[1..5].try_into().unwrap(),
        ))),
        language,
        payload: (header[0] & 2 != 0).then_some(payload),
    })
}

/// The metadata slot follows the indexed fields and precedes any synonym
/// groups. An absent slot is an empty range at the same insertion point.
pub(super) fn metadata_slot(raw: &[u8]) -> io::Result<(Metadata<'_>, std::ops::Range<usize>)> {
    indexing_options(raw)?;
    let mut tail = &raw[MAGIC.len() + 8..];
    let mut previous = None;
    while !tail.is_empty() {
        let start = raw.len() - tail.len();
        let c = column(&mut tail, previous)?;
        previous = Some(c.index);
        if c.index == METADATA {
            return Ok((metadata(c.value)?, start..raw.len() - tail.len()));
        }
        if c.index == SYNONYMS {
            return Ok((Metadata::new(1.), start..start));
        }
    }
    Ok((Metadata::new(1.), raw.len()..raw.len()))
}

pub(super) fn admitted(raw: &[u8]) -> io::Result<bool> {
    let (_, columns) = decode(raw)?;
    Ok(document_metadata(&columns)?.is_none_or(|metadata| metadata.admitted))
}

fn column<'a>(raw: &mut &'a [u8], previous: Option<usize>) -> io::Result<Column<'a>> {
    let (header, tail) = raw.split_first_chunk::<16>().ok_or_else(corrupt)?;
    let index = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
    if previous.is_some_and(|old| old >= index) {
        return Err(corrupt());
    }
    let size = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
    let expires = u64::from_le_bytes(header[8..].try_into().unwrap());
    let (value, rest) = tail.split_at_checked(size).ok_or_else(corrupt)?;
    *raw = rest;
    Ok(Column {
        index,
        value,
        expires: (expires != 0).then_some(expires),
    })
}

// Bulk sort needs only one key. Ingestion still validates the whole projection.
pub(super) fn sort_key(mut raw: &[u8], target: usize) -> Option<&[u8]> {
    indexing_options(raw).ok()?;
    raw = &raw[MAGIC.len() + 8..];
    let mut previous = None;
    while !raw.is_empty() {
        let c = column(&mut raw, previous).ok()?;
        if c.index >= target {
            return (c.index == target).then_some(c.value);
        }
        previous = Some(c.index);
    }
    None
}

pub(super) fn decode(mut raw: &[u8]) -> io::Result<(IndexingOptions, Vec<Column<'_>>)> {
    let options = indexing_options(raw)?;
    raw = &raw[MAGIC.len() + 8..];
    let mut columns = Vec::new();
    while !raw.is_empty() {
        columns.push(column(
            &mut raw,
            columns.last().map(|c: &Column<'_>| c.index),
        )?);
    }
    Ok((options, columns))
}

fn indexing_options(raw: &[u8]) -> io::Result<IndexingOptions> {
    let header = raw
        .strip_prefix(MAGIC)
        .and_then(|raw| raw.get(..8))
        .ok_or_else(corrupt)?;
    let min_stem = u32::from_le_bytes(header[..4].try_into().unwrap());
    let min_phonetic = u32::from_le_bytes(header[4..].try_into().unwrap());
    let options = IndexingOptions {
        min_stem,
        min_phonetic,
    };
    options.valid().then_some(options).ok_or_else(corrupt)
}

fn corrupt() -> io::Error {
    invalid("ERR invalid search index projection")
}

fn append(out: &mut Vec<u8>, index: usize, value: &[u8], expires: Option<u64>) -> io::Result<()> {
    if out.len().saturating_add(value.len()).saturating_add(16) > MAX {
        return Err(invalid("ERR document exceeds search index limit"));
    }
    out.extend_from_slice(&(index as u32).to_le_bytes());
    out.extend_from_slice(&(value.len() as u32).to_le_bytes());
    out.extend_from_slice(&expires.unwrap_or(0).to_le_bytes());
    out.extend_from_slice(value);
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    Encoded(&'a [u8]),
    LiveHash(&'a dyn crate::native::HashView),
}

// A single, untimed HASH vector moves with its owner. Keep the field name
// (which can differ from its alias) and the capture settings in the posting.
// Resolve it only inside the same read cut as the posting.
const HASH_VECTOR: &[u8] = b"FV\x01";
pub(super) fn posting(
    schema: &Schema,
    key: &[u8],
    source: Source<'_>,
    now: u64,
    options: IndexingOptions,
) -> io::Result<Vec<u8>> {
    let mut raw = capture_from(schema, key, source, now, options)?;
    if schema.source == DocumentKind::Hash
        && let [field] = schema.fields.as_slice()
        && matches!(field.kind, FieldKind::Vector(_))
        && field.source.len() + 32 < raw.len()
        && let [
            Column {
                index: 0,
                expires: None,
                ..
            },
        ] = decode(&raw)?.1.as_slice()
    {
        raw.truncate(MAGIC.len() + 8);
        raw[..MAGIC.len()].copy_from_slice(HASH_VECTOR);
        raw.extend_from_slice(&field.source);
    }
    Ok(raw)
}

pub(super) fn is_reference(raw: &[u8]) -> bool {
    raw.starts_with(HASH_VECTOR)
}

pub(super) fn resolve<'a>(
    raw: &mut Vec<u8>,
    source: impl FnOnce() -> Option<&'a [u8]>,
) -> io::Result<()> {
    let Some(tail) = raw.strip_prefix(HASH_VECTOR) else {
        return Ok(());
    };
    let field = tail.get(8..).ok_or_else(corrupt)?;
    let mut value = None;
    if let Some(hash) = source()
        && DocumentKind::physical(hash) == Some(DocumentKind::Hash)
    {
        super::super::visit_hash_fields(hash, 0, |name, bytes, _| {
            if name == field {
                value = Some(bytes);
            }
            Ok(())
        })?;
    }
    raw.truncate(MAGIC.len() + 8);
    raw[..MAGIC.len()].copy_from_slice(MAGIC);
    if let Some(value) = value {
        append(raw, 0, value, None)?;
    }
    Ok(())
}

fn hash_metadata<'a>(
    schema: &Schema,
    key: &[u8],
    field: impl Fn(&[u8]) -> Option<&'a [u8]>,
) -> Metadata<'a> {
    let mut metadata = Metadata::new(schema.options.score());
    metadata.admitted = schema.options.filter.as_ref().is_none_or(|filter| {
        filter.evaluate(&|name| {
            if name == b"__key" {
                Some(super::expression::Value::Bytes(std::borrow::Cow::Borrowed(
                    key,
                )))
            } else {
                field(name)
                    .map(|value| super::expression::Value::Bytes(std::borrow::Cow::Borrowed(value)))
            }
        })
    });
    if !metadata.admitted {
        return metadata;
    }
    if let Some(value) = schema
        .options
        .score_field
        .as_ref()
        .and_then(|name| field(name))
        && let Some(score) = std::str::from_utf8(value)
            .ok()
            .and_then(|value| value.parse::<f64>().ok())
            .filter(|value| !value.is_nan())
    {
        metadata.score = f64::from(score as f32);
    }
    if let Some(value) = schema
        .options
        .language_field
        .as_ref()
        .and_then(|name| field(name))
        && let Ok(language) = std::str::from_utf8(value)
        && language != schema.language
        && text::stemmer(language).is_ok()
    {
        metadata.language = Some(language);
    }
    metadata.payload = schema
        .options
        .payload_field
        .as_ref()
        .and_then(|name| field(name));
    metadata
}

/// FILTER and the per-document options may read fields that were never
/// indexed. Resolve them against the current HASH even for old postings
/// whose last timed field was already reclaimed before restart.
pub(super) fn observe_hash(
    raw: &[u8],
    schema: &Schema,
    key: &[u8],
    hash: &[u8],
    now: u64,
) -> io::Result<(Option<Vec<u8>>, Option<u64>)> {
    let mut fields = smallvec::SmallVec::<[(&[u8], &[u8]); 4]>::new();
    let mut deadline = None;
    super::super::visit_hash_fields(hash, now, |name, value, expires| {
        if schema.metadata_dependencies().any(|field| field == name) {
            fields.push((name, value));
            deadline = deadline.into_iter().chain(expires).min();
        }
        Ok(())
    })?;
    let live = hash_metadata(schema, key, |name| {
        fields.iter().find_map(|&(k, v)| (k == name).then_some(v))
    });
    let (stored, slot) = metadata_slot(raw)?;
    if live.matches(&stored) {
        return Ok((None, deadline));
    }
    // Rejected postings have no columns. Only a newly admitted document
    // requires a capture. Preserve the original columns and synonym groups
    // across unrelated schema changes made with SKIPINITIALSCAN.
    let out = if !live.admitted {
        let mut out = raw[..MAGIC.len() + 8].to_vec();
        live.append(&mut out)?;
        out
    } else if !stored.admitted {
        capture_from(
            schema,
            key,
            Source::Encoded(hash),
            now,
            indexing_options(raw)?,
        )?
    } else {
        let mut out = raw[..slot.start].to_vec();
        live.append_if_needed(&mut out)?;
        out.extend_from_slice(&raw[slot.end..]);
        out
    };
    Ok((Some(out), deadline))
}

/// Capture only the columns or JSON path matches used by this schema.
fn capture_from(
    schema: &Schema,
    key: &[u8],
    source: Source<'_>,
    now: u64,
    options: IndexingOptions,
) -> io::Result<Vec<u8>> {
    let mut out = MAGIC.to_vec();
    if !options.valid() {
        return Err(invalid("ERR invalid minimum stem length"));
    }
    out.extend_from_slice(&options.min_stem.to_le_bytes());
    out.extend_from_slice(&options.min_phonetic.to_le_bytes());
    let mut groups = BTreeMap::<(usize, Vec<u8>), usize>::new();
    match schema.source {
        DocumentKind::Hash => {
            let mut fields = BTreeMap::new();
            match source {
                Source::Encoded(raw) => {
                    super::super::visit_hash_fields(raw, now, |field, value, expires| {
                        if schema.references(field) {
                            fields.insert(field, (value, expires));
                        }
                        Ok(())
                    })?;
                }
                Source::LiveHash(view) => {
                    // Read precisely the projection dependencies. In particular a
                    // FILTER may refer to fields absent from the public schema.
                    for name in schema.dependencies() {
                        if let Some((v, t)) = view.field(name)
                            && (t == 0 || t >= now)
                        {
                            fields.insert(name, (v, (t != 0).then_some(t)));
                        }
                    }
                }
            }
            let metadata = hash_metadata(schema, key, |name| {
                fields.get(name).map(|&(value, _)| value)
            });
            if !metadata.admitted {
                metadata.append(&mut out)?;
                return Ok(out);
            }
            for (index, field) in schema.fields.iter().enumerate() {
                if field.options.noindex && !field.options.sortable {
                    continue;
                }
                let Some(&(value, expires)) = fields.get(field.source.as_slice()) else {
                    continue;
                };
                append(&mut out, index, value, expires)?;
                synonyms(schema, index, value, metadata.language, &mut groups);
            }
            metadata.append_if_needed(&mut out)?;
        }
        DocumentKind::Json => {
            let mut metadata = Metadata::new(schema.options.score());
            let Source::Encoded(raw) = source else {
                return Err(corrupt());
            };
            let value = json::document(raw)?;
            let lookup = |path: &[u8]| -> Option<&Value> {
                DocumentPath::parse(path)
                    .ok()?
                    .matches(&value)
                    .ok()?
                    .first()
                    .copied()
            };
            metadata.admitted = schema.options.filter.as_ref().is_none_or(|filter| {
                filter.evaluate(&|name| {
                    if name == b"__key" {
                        Some(super::expression::Value::Bytes(std::borrow::Cow::Borrowed(
                            key,
                        )))
                    } else {
                        lookup(name).map(super::schema::json_value)
                    }
                })
            });
            if !metadata.admitted {
                metadata.append(&mut out)?;
                return Ok(out);
            }
            if let Some(score) = schema
                .options
                .score_field
                .as_deref()
                .and_then(lookup)
                .and_then(Value::as_f64)
            {
                metadata.score = f64::from(score as f32);
            }
            if let Some(language) = schema
                .options
                .language_field
                .as_deref()
                .and_then(lookup)
                .and_then(Value::as_str)
                && language != schema.language
                && text::stemmer(language).is_ok()
            {
                metadata.language = Some(language);
            }
            for (index, field) in schema.fields.iter().enumerate() {
                if field.options.noindex && !field.options.sortable {
                    continue;
                }
                let path = DocumentPath::parse(&field.source)?;
                let values = path.matches(&value)?;
                if !values.is_empty() {
                    append(
                        &mut out,
                        index,
                        &serde_json::to_vec(&values).map_err(io::Error::other)?,
                        None,
                    )?;
                    for value in values {
                        match value {
                            Value::String(value) => synonyms(
                                schema,
                                index,
                                value.as_bytes(),
                                metadata.language,
                                &mut groups,
                            ),
                            Value::Number(value) => synonyms(
                                schema,
                                index,
                                value.to_string().as_bytes(),
                                metadata.language,
                                &mut groups,
                            ),
                            Value::Array(values) => {
                                for value in values.iter().filter_map(Value::as_str) {
                                    synonyms(
                                        schema,
                                        index,
                                        value.as_bytes(),
                                        metadata.language,
                                        &mut groups,
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            metadata.append_if_needed(&mut out)?;
        }
    }
    if !groups.is_empty() {
        let groups: Vec<_> = groups
            .into_iter()
            .map(|((column, group), count)| (column, group, count))
            .collect();
        append(
            &mut out,
            SYNONYMS,
            &serde_json::to_vec(&groups).map_err(io::Error::other)?,
            None,
        )?;
    }
    Ok(out)
}

fn synonyms(
    schema: &Schema,
    column: usize,
    value: &[u8],
    language: Option<&str>,
    groups: &mut BTreeMap<(usize, Vec<u8>), usize>,
) {
    if schema.synonyms.is_empty() || !matches!(schema.fields[column].kind, FieldKind::Text) {
        return;
    }
    let Ok(language) = text::stemmer(language.unwrap_or(&schema.language)) else {
        return;
    };
    for token in text::tokens_for(language, value) {
        let word = text::lowercase(&token);
        for (group, words) in &schema.synonyms {
            if words.contains(&word) {
                *groups.entry((column, group.clone())).or_default() += 1;
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../tests/unit/native/search/projection.rs"]
mod tests;
