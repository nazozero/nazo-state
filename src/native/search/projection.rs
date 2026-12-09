//! Persist the indexed columns independently from the value currently bound to
//! a Redis key. Key metadata can move without a reindex notification; retaining
//! these columns is what keeps the actual posting facts stable in that case.
use super::{DocumentKind, DocumentPath, FieldKind, IndexingOptions, Schema, invalid, json, text};
use serde_json::Value;
use std::{collections::BTreeMap, io};

const MAGIC: &[u8] = b"FP\x02";
pub(super) const SYNONYMS: usize = u32::MAX as usize;
const MAX: usize = 8 * 1024 * 1024;

pub(super) fn is_projection(raw: &[u8]) -> bool {
    raw.starts_with(MAGIC)
}

pub(super) struct Column<'a> {
    pub index: usize,
    pub value: &'a [u8],
    pub expires: Option<u64>,
}

pub(super) fn columns(mut raw: &[u8]) -> io::Result<Vec<Column<'_>>> {
    indexing_options(raw)?;
    raw = &raw[MAGIC.len() + 4..];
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
        .and_then(|raw| raw.get(..4))
        .ok_or_else(corrupt)?;
    let min_stem = u32::from_le_bytes(header.try_into().unwrap());
    if min_stem < 2 {
        return Err(corrupt());
    }
    Ok(IndexingOptions { min_stem })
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
    raw: &[u8],
    now: u64,
    options: IndexingOptions,
) -> io::Result<Vec<u8>> {
    let mut out = MAGIC.to_vec();
    if options.min_stem < 2 {
        return Err(invalid("ERR invalid minimum stem length"));
    }
    out.extend_from_slice(&options.min_stem.to_le_bytes());
    let mut groups = BTreeMap::<(usize, Vec<u8>), usize>::new();
    match schema.source {
        DocumentKind::Hash => {
            let mut fields = BTreeMap::new();
            super::super::visit_hash_fields(raw, now, |field, value, expires| {
                if schema
                    .fields
                    .iter()
                    .any(|f| f.source == field && (!f.options.noindex || f.options.sortable))
                {
                    fields.insert(field.to_vec(), (value.to_vec(), expires));
                }
                Ok(())
            })?;
            for (index, field) in schema.fields.iter().enumerate() {
                if (field.options.noindex && !field.options.sortable)
                    || !fields.contains_key(field.source.as_slice())
                {
                    continue;
                }
                let (value, expires) = &fields[field.source.as_slice()];
                append(&mut out, index, value, *expires)?;
                synonyms(schema, index, value, &mut groups);
            }
        }
        DocumentKind::Json => {
            let value = json::document(raw)?;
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
                            Value::String(value) => {
                                synonyms(schema, index, value.as_bytes(), &mut groups)
                            }
                            Value::Number(value) => {
                                synonyms(schema, index, value.to_string().as_bytes(), &mut groups)
                            }
                            Value::Array(values) => {
                                for value in values.iter().filter_map(Value::as_str) {
                                    synonyms(schema, index, value.as_bytes(), &mut groups);
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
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
    groups: &mut BTreeMap<(usize, Vec<u8>), usize>,
) {
    if schema.synonyms.is_empty() || !matches!(schema.fields[column].kind, FieldKind::Text) {
        return;
    }
    for token in text::tokens(value) {
        let word = text::lowercase(&token);
        for (group, words) in &schema.synonyms {
            if words.contains(&word) {
                *groups.entry((column, group.clone())).or_default() += 1;
            }
        }
    }
}
