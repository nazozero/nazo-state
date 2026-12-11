//! Stable Search metadata framing, shared by indexing and reduced-build admission.
//! This module contains no query, projection, JSONPath or geometry runtime.
use crate::DatabaseId;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, io};

pub const CATALOG: &[u8] = b"\xffFT";
pub(crate) const DOCUMENT: &[u8] = b"\xffFD";
pub(crate) const COUNTER: &[u8] = b"\xffFC";
pub(crate) const FORMAT: &[u8] = b"FO\x02";
pub(crate) const LEGACY_FORMAT: &[u8] = b"FO\x01";

/// Decode the user namespace without admitting reserved metadata keys.
pub(crate) fn logical_key(physical: &[u8]) -> Option<&[u8]> {
    if physical.first() == Some(&0xff) {
        physical.get(9..)
    } else {
        Some(physical)
    }
}

pub(crate) struct RecordView<'a> {
    pub source: std::borrow::Cow<'a, [u8]>,
    pub display: &'a [u8],
    pub projection: &'a [u8],
    pub sequence: u64,
}

pub(crate) fn decode(
    raw: &[u8],
    mut emit: impl FnMut(&[u8], RecordView<'_>) -> io::Result<()>,
) -> io::Result<()> {
    let (mut raw, legacy) = if let Some(raw) = raw.strip_prefix(FORMAT) {
        (raw, false)
    } else if let Some(raw) = raw.strip_prefix(LEGACY_FORMAT) {
        (raw, true)
    } else {
        return Err(corrupt());
    };
    while !raw.is_empty() {
        let header_size = if legacy { 16 } else { 24 };
        let head = raw.get(..header_size).ok_or_else(corrupt)?;
        let index_len = u32::from_le_bytes(head[..4].try_into().unwrap()) as usize;
        let source_len = u32::from_le_bytes(head[4..8].try_into().unwrap()) as usize;
        let display_len = if legacy {
            0
        } else {
            u32::from_le_bytes(head[8..12].try_into().unwrap()) as usize
        };
        let projection_len = if legacy {
            0
        } else {
            u32::from_le_bytes(head[12..16].try_into().unwrap()) as usize
        };
        let sequence = u64::from_le_bytes(head[header_size - 8..].try_into().unwrap());
        let total = index_len
            .checked_add(source_len)
            .and_then(|n| n.checked_add(display_len))
            .and_then(|n| n.checked_add(projection_len))
            .ok_or_else(corrupt)?;
        let identity = raw
            .get(header_size..header_size.checked_add(total).ok_or_else(corrupt)?)
            .ok_or_else(corrupt)?;
        let index = &identity[..index_len];
        let source = &identity[index_len..index_len + source_len];
        let display = if legacy {
            source
        } else {
            &identity[index_len + source_len..index_len + source_len + display_len]
        };
        let projection = &identity[index_len + source_len + display_len..];
        let source = if legacy && source.first() == Some(&0xff) {
            std::borrow::Cow::Owned(DatabaseId(0).with_key(source, <[u8]>::to_vec))
        } else {
            std::borrow::Cow::Borrowed(source)
        };
        emit(
            index,
            RecordView {
                source,
                display,
                projection,
                sequence,
            },
        )?;
        raw = &raw[header_size + total..];
    }
    Ok(())
}

fn corrupt() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "invalid search document order")
}

// Encoded schema data is separate from a full build's compiled Filter.
// The byte form is identical for both specializations; only Search compiles it.
#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Coordinates {
    Flat,
    #[default]
    Spherical,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub enum Calibration {
    Centered(Vec<f32>),
    Global(f32, f32),
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct IndexOptions<F> {
    /// Preserve the configured f64 score exactly, including NaN. Indexed
    /// documents independently retain the reference's f32 score precision.
    pub default_score: u64,
    pub filter: Option<F>,
    pub language_field: Option<Vec<u8>>,
    pub score_field: Option<Vec<u8>>,
    pub payload_field: Option<Vec<u8>>,
    pub temporary_seconds: Option<i64>,
    pub no_offsets: bool,
    pub no_fields: bool,
    pub no_frequencies: bool,
    pub no_highlight: bool,
    pub max_text_fields: bool,
    pub skip_initial_scan: bool,
    pub custom_stopwords: bool,
}
impl<F> Default for IndexOptions<F> {
    fn default() -> Self {
        Self {
            default_score: 1f64.to_bits(),
            filter: None,
            language_field: None,
            score_field: None,
            payload_field: None,
            temporary_seconds: None,
            no_offsets: false,
            no_fields: false,
            no_frequencies: false,
            no_highlight: false,
            max_text_fields: false,
            skip_initial_scan: false,
            custom_stopwords: false,
        }
    }
}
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
#[serde(bound(deserialize = "F: Deserialize<'de>"))]
pub struct Schema<F> {
    #[serde(default)]
    pub options: IndexOptions<F>,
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
