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

pub(super) fn is_projection(raw: &[u8]) -> bool {
    raw.starts_with(MAGIC)
}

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

pub(super) fn admitted(raw: &[u8]) -> io::Result<bool> {
    if !is_projection(raw) {
        return Ok(true);
    }
    for column in columns(raw)? {
        if column.index == METADATA {
            return Ok(metadata(column.value)?.admitted);
        }
    }
    Ok(true)
}

pub(super) fn columns(mut raw: &[u8]) -> io::Result<Vec<Column<'_>>> {
    indexing_options(raw)?;
    raw = &raw[MAGIC.len() + 8..];
    let mut columns = Vec::new();
    while !raw.is_empty() {
        let (header, tail) = raw.split_first_chunk::<16>().ok_or_else(corrupt)?;
        let index = u32::from_le_bytes(header[..4].try_into().unwrap()) as usize;
        let size = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
        let expires = u64::from_le_bytes(header[8..].try_into().unwrap());
        let value = tail.get(..size).ok_or_else(corrupt)?;
        if columns
            .last()
            .is_some_and(|old: &Column<'_>| old.index >= index)
        {
            return Err(corrupt());
        }
        columns.push(Column {
            index,
            value,
            expires: (expires != 0).then_some(expires),
        });
        raw = &tail[size..];
    }
    Ok(columns)
}

pub(super) fn indexing_options(raw: &[u8]) -> io::Result<IndexingOptions> {
    let header = raw
        .strip_prefix(MAGIC)
        .and_then(|raw| raw.get(..8))
        .ok_or_else(corrupt)?;
    let min_stem = u32::from_le_bytes(header[..4].try_into().unwrap());
    let min_phonetic = u32::from_le_bytes(header[4..].try_into().unwrap());
    if min_stem < 2 || min_phonetic == 0 {
        return Err(corrupt());
    }
    Ok(IndexingOptions {
        min_stem,
        min_phonetic,
    })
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

/// Hash values retain only columns read by this schema. JSON paths retain only
/// their matched values, so unrelated subtrees are never mirrored in the index.
pub(super) fn capture(
    schema: &Schema,
    key: &[u8],
    raw: &[u8],
    now: u64,
    options: IndexingOptions,
) -> io::Result<Vec<u8>> {
    capture_from(schema, key, Source::Encoded(raw), now, options)
}

#[derive(Clone, Copy)]
pub(super) enum Source<'a> {
    Encoded(&'a [u8]),
    LiveHash(&'a dyn crate::native::HashView),
}

pub(super) fn capture_from(
    schema: &Schema,
    key: &[u8],
    source: Source<'_>,
    now: u64,
    options: IndexingOptions,
) -> io::Result<Vec<u8>> {
    let mut out = MAGIC.to_vec();
    if options.min_stem < 2 || options.min_phonetic == 0 {
        return Err(invalid("ERR invalid minimum stem length"));
    }
    out.extend_from_slice(&options.min_stem.to_le_bytes());
    out.extend_from_slice(&options.min_phonetic.to_le_bytes());
    let mut groups = BTreeMap::<(usize, Vec<u8>), usize>::new();
    let mut metadata = Metadata {
        admitted: true,
        score: schema.options.score(),
        language: None,
        payload: None,
    };
    let mut metadata_owned = Vec::new();
    match schema.source {
        DocumentKind::Hash => {
            let mut fields = BTreeMap::new();
            match source {
                Source::Encoded(raw) => {
                    super::super::visit_hash_fields(raw, now, |field, value, expires| {
                        if schema.options.references(field)
                            || schema.fields.iter().any(|f| {
                                f.source == field && (!f.options.noindex || f.options.sortable)
                            })
                        {
                            fields.insert(field.to_vec(), (value.to_vec(), expires));
                        }
                        Ok(())
                    })?;
                }
                Source::LiveHash(view) => {
                    // Read precisely the projection dependencies. In particular a
                    // FILTER may refer to fields absent from the public schema.
                    let opts = &schema.options;
                    let names = schema
                        .fields
                        .iter()
                        .filter(|f| !f.options.noindex || f.options.sortable)
                        .map(|f| &f.source)
                        .chain(opts.language_field.iter())
                        .chain(opts.score_field.iter())
                        .chain(opts.payload_field.iter())
                        .chain(opts.filter.iter().flat_map(|f| f.properties()));
                    for name in names {
                        if let Some((v, t)) = view.field(name)
                            && (t == 0 || t >= now)
                        {
                            fields.insert(name.clone(), (v.to_vec(), (t != 0).then_some(t)));
                        }
                    }
                }
            }
            metadata.admitted = schema.options.filter.as_ref().is_none_or(|filter| {
                filter.evaluate(&|name| {
                    if name == b"__key" {
                        Some(super::expression::Value::Bytes(std::borrow::Cow::Borrowed(
                            key,
                        )))
                    } else {
                        fields.get(name).map(|(value, _)| {
                            super::expression::Value::Bytes(std::borrow::Cow::Borrowed(value))
                        })
                    }
                })
            });
            if !metadata.admitted {
                metadata.append(&mut out)?;
                return Ok(out);
            }
            if let Some((value, _)) = schema
                .options
                .score_field
                .as_ref()
                .and_then(|name| fields.get(name))
                && let Some(score) = std::str::from_utf8(value)
                    .ok()
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| !value.is_nan())
            {
                metadata.score = f64::from(score as f32);
            }
            if let Some((value, _)) = schema
                .options
                .language_field
                .as_ref()
                .and_then(|name| fields.get(name))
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
                .and_then(|name| fields.get(name))
                .map(|(value, _)| value.as_slice());
            for (index, field) in schema.fields.iter().enumerate() {
                if (field.options.noindex && !field.options.sortable)
                    || !fields.contains_key(field.source.as_slice())
                {
                    continue;
                }
                let (value, expires) = &fields[field.source.as_slice()];
                append(&mut out, index, value, *expires)?;
                synonyms(schema, index, value, metadata.language, &mut groups);
            }
            if (metadata.score as f32).to_bits() != 1f32.to_bits()
                || metadata.language.is_some()
                || metadata.payload.is_some()
            {
                metadata.append(&mut metadata_owned)?;
            }
        }
        DocumentKind::Json => {
            let Source::Encoded(raw) = source else {
                return Err(corrupt());
            };
            let value = json::document(raw)?;
            metadata.admitted = schema.options.filter.as_ref().is_none_or(|filter| {
                filter.evaluate(&|name| {
                    if name == b"__key" {
                        Some(super::expression::Value::Bytes(std::borrow::Cow::Borrowed(
                            key,
                        )))
                    } else {
                        DocumentPath::parse(name)
                            .ok()?
                            .matches(&value)
                            .ok()?
                            .first()
                            .copied()
                            .map(super::schema::json_value)
                    }
                })
            });
            if !metadata.admitted {
                metadata.append(&mut out)?;
                return Ok(out);
            }
            let lookup = |path: &[u8]| -> Option<&Value> {
                DocumentPath::parse(path)
                    .ok()?
                    .matches(&value)
                    .ok()?
                    .first()
                    .copied()
            };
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
            if (metadata.score as f32).to_bits() != 1f32.to_bits()
                || metadata.language.is_some()
                || metadata.payload.is_some()
            {
                metadata.append(&mut metadata_owned)?;
            }
        }
    }
    if out.len().saturating_add(metadata_owned.len()) > MAX {
        return Err(invalid("ERR document exceeds search index limit"));
    }
    out.extend_from_slice(&metadata_owned);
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
mod tests {
    use super::*;
    use crate::native::search::{DocumentFields, Field, SearchIndex, SearchMatch, document_field};
    use std::sync::{Arc, atomic::AtomicBool};

    #[test]
    fn json_numeric_columns_and_loads_preserve_stored_float_bits() {
        let schema = Schema {
            options: Default::default(),
            identity: b"numbers".to_vec(),
            incarnation: 0,
            language: "english".into(),
            stopwords: Vec::new(),
            models: BTreeMap::new(),
            synonyms: Vec::new(),
            source: DocumentKind::Json,
            prefixes: Vec::new(),
            fields: vec![Field {
                source: b"$.n".to_vec(),
                name: b"n".to_vec(),
                kind: FieldKind::Numeric,
                options: super::super::FieldOptions {
                    sortable: true,
                    ..Default::default()
                },
            }],
        };
        let index = SearchIndex::new(schema.clone()).unwrap();
        for number in [
            "0.0000000012345678901234567",
            "-0.0",
            "0.30000001192092896",
            "1.2345678901234567e-200",
            "1.2345678901234567e200",
            "9007199254740993",
        ] {
            let raw = json::json_from_document(format!("{{\"n\":{number}}}").as_bytes()).unwrap();
            let expected = json::document(&raw).unwrap()["n"]
                .as_f64()
                .unwrap()
                .to_bits();
            let captured = capture(&schema, b"doc", &raw, 0, IndexingOptions::default()).unwrap();
            let (restored, _) = index
                .parse_document(0, b"doc", Arc::from(captured.clone()))
                .unwrap();
            assert_eq!(
                restored.unwrap().numbers[&0][0].to_bits(),
                expected,
                "{number}"
            );
            let failed = AtomicBool::new(false);
            let cached = SearchMatch {
                explanation: None,
                identity: b"doc",
                sequence: 0,
                failed: &failed,
                score: 1.,
                docscore: 1.,
                payload: None,
                name: b"doc",
                distance: None,
                fields: &[],
                json_source: None,
                projection: Some(&captured),
            };
            let fields = DocumentFields::Json(raw.clone());
            let live = cached.with_fields(&fields);
            for dialect in 1..=4 {
                let field = document_field(&schema, &raw, 0, b"$.n", dialect)
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    field.number().unwrap().to_bits(),
                    expected,
                    "{number}/{dialect}"
                );
                for hit in [&cached, &live] {
                    let value = hit
                        .project_expression(&schema, b"n", dialect, true)
                        .unwrap()
                        .unwrap();
                    assert_eq!(
                        value.number().unwrap().to_bits(),
                        expected,
                        "{number}/{dialect}"
                    );
                }
            }
        }
    }
}
