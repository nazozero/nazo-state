//! Translate script values at the client RESP boundary.
use super::{MAX_BYTES, invalid};
use crate::{resp, resp_codec::RespVersion};
use omnilua::{Lua, Value};

pub(super) fn line(out: &mut Vec<u8>, prefix: &[u8], bytes: &[u8]) {
    out.extend_from_slice(prefix);
    out.extend(
        bytes
            .iter()
            .map(|&b| if matches!(b, b'\r' | b'\n') { b' ' } else { b }),
    );
    out.extend_from_slice(b"\r\n");
}

pub(super) fn tag(lua: &Lua, key: &str, bytes: &[u8]) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    table.raw_set(key, lua.create_string(bytes)?)?;
    Ok(Value::Table(table))
}

#[cfg(feature = "search")]
type OwnedSpellRows = Vec<(Vec<u8>, Vec<(Vec<u8>, usize)>)>;

#[cfg(feature = "json")]
enum OwnedJsonReadAtom {
    Scalar(crate::engine::JsonScalar),
    Keys(std::ops::Range<usize>),
}
#[cfg(feature = "json")]
pub(super) struct OwnedJsonRead {
    atoms: smallvec::SmallVec<[OwnedJsonReadAtom; 1]>,
    bytes: Vec<u8>,
    spans: Vec<std::ops::Range<usize>>,
    array: bool,
    extra: bool,
}
#[cfg(feature = "json")]
impl OwnedJsonRead {
    fn from_page(page: &crate::engine::JsonReadPage<'_>) -> Self {
        let mut bytes = Vec::new();
        let mut spans = Vec::new();
        let atoms = page
            .atoms
            .iter()
            .map(|atom| match atom {
                crate::engine::JsonAtom::Scalar(scalar) => OwnedJsonReadAtom::Scalar(*scalar),
                crate::engine::JsonAtom::Keys(map) => {
                    let start = spans.len();
                    for key in map.keys() {
                        let at = bytes.len();
                        bytes.extend_from_slice(key.as_bytes());
                        spans.push(at..bytes.len());
                    }
                    OwnedJsonReadAtom::Keys(start..spans.len())
                }
            })
            .collect();
        Self {
            atoms,
            bytes,
            spans,
            array: page.array,
            extra: page.extra,
        }
    }
    fn into_lua(self, lua: &Lua, inner: RespVersion) -> omnilua::Result<Value> {
        read_json_projection(
            lua,
            self.array,
            self.extra,
            self.atoms.len(),
            |i| match &self.atoms[i] {
                OwnedJsonReadAtom::Scalar(scalar) => json_scalar(lua, *scalar, inner),
                OwnedJsonReadAtom::Keys(keys) => read_array(
                    lua,
                    self.spans[keys.clone()]
                        .iter()
                        .map(|span| Some(&self.bytes[span.clone()])),
                    inner,
                    None,
                ),
            },
        )
    }
}

/// The Function VM lives on another thread. Hold one packed payload for
/// arrays instead of serializing protocol frames or allocating per element.
pub(super) enum FunctionReply {
    Bulk(Option<Box<[u8]>>),
    #[cfg(feature = "timeseries")]
    IntegerDouble(crate::engine::IntegerDouble),
    #[cfg(feature = "timeseries")]
    SeriesRows(Vec<nazo_state::native::timeseries::Sample>),
    #[cfg(feature = "timeseries")]
    SeriesAligned(crate::commands::timeseries::AlignedPage),
    #[cfg(feature = "timeseries")]
    SeriesQuery(crate::commands::timeseries::QueryPage),
    #[cfg(feature = "timeseries")]
    SeriesInfo {
        bytes: Vec<u8>,
        fields: crate::commands::timeseries::SeriesInfo<std::ops::Range<usize>>,
    },
    #[cfg(feature = "json")]
    JsonValues(crate::engine::JsonValues),
    #[cfg(feature = "json")]
    JsonDocument(Box<crate::engine::JsonDocumentPage<'static>>),
    #[cfg(feature = "json")]
    JsonRead(OwnedJsonRead),
    Integer(i64),
    Score(f64),
    Scores(Vec<Option<f64>>),
    RankScore(i64, f64),
    #[cfg(any(feature = "probabilistic", feature = "timeseries"))]
    IntegerResults(smallvec::SmallVec<[Result<i64, String>; 8]>),
    Unsigned(u64),
    #[cfg(any(feature = "probabilistic", feature = "vector"))]
    Boolean(bool),
    #[cfg(feature = "vector")]
    VectorInfo(nazo_state::native::VectorInfo),
    #[cfg(feature = "vector")]
    VectorEmbedding(Vec<f32>),
    #[cfg(feature = "vector")]
    VectorRaw(nazo_state::native::VectorRaw),
    #[cfg(feature = "vector")]
    VectorLinks {
        bytes: Vec<u8>,
        rows: Vec<(std::ops::Range<usize>, f64)>,
        ends: Vec<usize>,
        scores: bool,
    },
    #[cfg(feature = "vector")]
    VectorHits {
        bytes: Vec<u8>,
        rows: Vec<(std::ops::Range<usize>, f64, Option<std::ops::Range<usize>>)>,
        scores: bool,
        attributes: bool,
    },
    #[cfg(feature = "probabilistic")]
    SketchFlags {
        values: smallvec::SmallVec<[Result<i64, String>; 8]>,
        integer: bool,
    },
    #[cfg(feature = "probabilistic")]
    SketchItems(Vec<std::io::Result<Option<Vec<u8>>>>),
    #[cfg(feature = "probabilistic")]
    SketchList {
        bytes: Vec<u8>,
        spans: Vec<(std::ops::Range<usize>, u32)>,
        with_count: bool,
    },
    #[cfg(feature = "probabilistic")]
    SketchChunk {
        cursor: i64,
        data: Option<Box<[u8]>>,
    },
    #[cfg(feature = "probabilistic")]
    SketchDouble(f64),
    #[cfg(feature = "probabilistic")]
    SketchDoubles(smallvec::SmallVec<[f64; 8]>),
    #[cfg(feature = "probabilistic")]
    SketchInfo {
        fields: smallvec::SmallVec<[(&'static str, Option<crate::engine::NumberValue>); 8]>,
        single: bool,
    },
    StreamRange(crate::commands::stream_range::OwnedStreamPage),
    StreamBatch(crate::commands::stream_range::OwnedStreamBatch),
    GroupRead(crate::commands::groups::projected::GroupPage),
    ClaimRead(crate::commands::groups::projected::ClaimPage),
    StreamInfo(crate::commands::groups::info_projected::InfoPage),
    DecimalPair([String; 2]),
    Collection(crate::commands::collections::CollectionPage),
    Scan(crate::commands::iterate::ScanPage),
    HashPairs(Vec<(Vec<u8>, Vec<u8>)>),
    #[cfg(feature = "search")]
    Suggestion {
        rows: Vec<(Vec<u8>, f64, Option<Vec<u8>>)>,
        scores: bool,
        payloads: bool,
    },
    Lcs(nazo_state::native::LcsResult, bool),
    PendingSummary(nazo_state::native::PendingSummary),
    PendingRows(Vec<nazo_state::native::PendingEntry>),
    Numbers {
        values: smallvec::SmallVec<[i64; 8]>,
        boolean: bool,
    },
    OptionalIntegers(smallvec::SmallVec<[Option<i64>; 4]>),
    IndexedValues {
        bytes: Vec<u8>,
        spans: Vec<(u64, std::ops::Range<usize>)>,
        with_values: bool,
    },
    Coordinates(smallvec::SmallVec<[Option<nazo_state::native::GeoPoint>; 8]>),
    GeoHits {
        bytes: Vec<u8>,
        hits: Vec<crate::engine::selection::GeoHit<std::ops::Range<usize>>>,
        scale: f64,
        options: crate::engine::selection::GeoOptions,
    },
    NumericFields(smallvec::SmallVec<[(&'static [u8], crate::engine::NumberValue); 12]>),
    BorrowedScores {
        bytes: Vec<u8>,
        spans: Vec<(std::ops::Range<usize>, f64)>,
        flat: bool,
    },
    Selection {
        key: Option<Box<[u8]>>,
        rows: crate::engine::selection::OwnedSelection,
    },
    Status(&'static [u8]),
    Null,
    BulkArray {
        bytes: Vec<u8>,
        spans: Vec<Option<std::ops::Range<usize>>>,
        set: bool,
        #[cfg(feature = "search")]
        search: Option<crate::engine::SearchPageMeta>,
    },
    #[cfg(feature = "search")]
    SearchFields(Box<crate::engine::SearchFields>),
    #[cfg(feature = "search")]
    SearchAggregate(Box<crate::search::aggregate::AggregatePage>),
    #[cfg(feature = "search")]
    Hybrid(Box<crate::search::hybrid::HybridPage>),
    #[cfg(feature = "search")]
    SearchProjection(crate::search::projection::ProjectionPage),
    #[cfg(feature = "search")]
    SearchProfile {
        result: Box<FunctionReply>,
        trace: crate::search::projection::ProjectionPage,
        hybrid: bool,
    },
    #[cfg(feature = "search")]
    SearchStatusNames(Vec<Vec<u8>>),
    #[cfg(feature = "search")]
    SearchPlan(String, bool),
    #[cfg(feature = "search")]
    SearchSynonyms(Vec<(Vec<u8>, Vec<Vec<u8>>)>),
    #[cfg(feature = "search")]
    Spell {
        rows: OwnedSpellRows,
        full: bool,
        documents: usize,
    },
    #[cfg(feature = "search")]
    LegacyDocuments(Box<crate::search::legacy::LegacyPage>),
    Encoded(Vec<u8>),
}

impl FunctionReply {
    pub(super) fn from_read(read: crate::engine::ReadReply<'_>, capacity: usize) -> Self {
        match read {
            crate::engine::ReadReply::Value { bytes, .. } => Self::Bulk(bytes.map(Box::from)),
            #[cfg(feature = "timeseries")]
            crate::engine::ReadReply::IntegerDouble(pair) => Self::IntegerDouble(*pair),
            #[cfg(feature = "timeseries")]
            crate::engine::ReadReply::SeriesRows(rows) => Self::SeriesRows(std::mem::take(rows)),
            #[cfg(feature = "timeseries")]
            crate::engine::ReadReply::SeriesAligned(page) => {
                Self::SeriesAligned(std::mem::take(page))
            }
            #[cfg(feature = "timeseries")]
            crate::engine::ReadReply::SeriesQuery(page) => Self::SeriesQuery(std::mem::take(page)),
            #[cfg(feature = "timeseries")]
            crate::engine::ReadReply::SeriesInfo(page) => {
                let mut bytes = Vec::new();
                let fields = page.take().expect("reply present").map_bytes(|value| {
                    let start = bytes.len();
                    bytes.extend_from_slice(value);
                    start..bytes.len()
                });
                Self::SeriesInfo { bytes, fields }
            }
            #[cfg(feature = "json")]
            crate::engine::ReadReply::JsonValues(page) => Self::JsonValues(std::mem::take(page)),
            #[cfg(feature = "json")]
            crate::engine::ReadReply::JsonDocument(mut page) => {
                Self::JsonDocument(Box::new(page.take_owned()))
            }
            #[cfg(feature = "json")]
            crate::engine::ReadReply::JsonRead(page) => {
                Self::JsonRead(OwnedJsonRead::from_page(page))
            }
            crate::engine::ReadReply::Integer(n) => Self::Integer(n),
            crate::engine::ReadReply::Score(n) => Self::Score(n),
            crate::engine::ReadReply::Scores(scores) => Self::Scores(scores.to_vec()),
            crate::engine::ReadReply::RankScore(rank, score) => Self::RankScore(rank, score),
            crate::engine::ReadReply::Unsigned(n) => Self::Unsigned(n),
            #[cfg(any(feature = "probabilistic", feature = "vector"))]
            crate::engine::ReadReply::Boolean(b) => Self::Boolean(b),
            #[cfg(feature = "vector")]
            crate::engine::ReadReply::VectorInfo(info) => Self::VectorInfo(*info),
            #[cfg(feature = "vector")]
            crate::engine::ReadReply::VectorEmbedding(values) => {
                Self::VectorEmbedding(std::mem::take(values))
            }
            #[cfg(feature = "vector")]
            crate::engine::ReadReply::VectorRaw(raw) => {
                Self::VectorRaw(nazo_state::native::VectorRaw {
                    encoding: raw.encoding,
                    data: raw.data.to_vec(),
                    norm: raw.norm,
                    range: raw.range,
                })
            }
            #[cfg(feature = "vector")]
            crate::engine::ReadReply::VectorLinks(page) => {
                let mut bytes = Vec::new();
                let mut rows = Vec::new();
                let mut ends = Vec::new();
                for layer in page.layers {
                    for hit in layer {
                        let start = bytes.len();
                        bytes.extend_from_slice(hit.member);
                        rows.push((start..bytes.len(), hit.score));
                    }
                    ends.push(rows.len());
                }
                Self::VectorLinks {
                    bytes,
                    rows,
                    ends,
                    scores: page.scores,
                }
            }
            #[cfg(feature = "vector")]
            crate::engine::ReadReply::VectorHits(page) => {
                let mut bytes = Vec::new();
                let rows = page
                    .rows
                    .iter()
                    .map(|hit| {
                        let start = bytes.len();
                        bytes.extend_from_slice(hit.member);
                        let member = start..bytes.len();
                        let attr = hit.attr.map(|v| {
                            let from = bytes.len();
                            bytes.extend_from_slice(v);
                            from..bytes.len()
                        });
                        (member, hit.score, attr)
                    })
                    .collect();
                Self::VectorHits {
                    bytes,
                    rows,
                    scores: page.scores,
                    attributes: page.attributes,
                }
            }
            #[cfg(feature = "probabilistic")]
            crate::engine::ReadReply::SketchFlags { values, kind } => Self::SketchFlags {
                values: values
                    .iter()
                    .map(|v| kind.number(v).map_err(ToString::to_string))
                    .collect(),
                integer: kind.integer(),
            },
            #[cfg(any(feature = "probabilistic", feature = "timeseries"))]
            crate::engine::ReadReply::IntegerResults { values, module } => Self::IntegerResults(
                values
                    .iter()
                    .map(|v| {
                        v.as_ref()
                            .map(|n| *n as i64)
                            .map_err(|e| crate::commands::integer_result_error(e, module))
                    })
                    .collect(),
            ),
            #[cfg(feature = "probabilistic")]
            crate::engine::ReadReply::SketchItems(rows) => Self::SketchItems(std::mem::take(rows)),
            #[cfg(feature = "probabilistic")]
            crate::engine::ReadReply::SketchList { rows, with_count } => {
                let mut bytes = Vec::new();
                let spans = rows
                    .iter()
                    .map(|(item, n)| {
                        let start = bytes.len();
                        bytes.extend_from_slice(crate::commands::probabilistic::topk_member(item));
                        (start..bytes.len(), *n)
                    })
                    .collect();
                Self::SketchList {
                    bytes,
                    spans,
                    with_count,
                }
            }
            #[cfg(feature = "probabilistic")]
            crate::engine::ReadReply::SketchChunk(chunk) => Self::SketchChunk {
                cursor: chunk.cursor,
                data: chunk.data.map(Box::from),
            },
            #[cfg(feature = "probabilistic")]
            crate::engine::ReadReply::SketchDouble(n) => Self::SketchDouble(n),
            #[cfg(feature = "probabilistic")]
            crate::engine::ReadReply::SketchDoubles(values) => {
                Self::SketchDoubles(smallvec::SmallVec::from_slice(values))
            }
            #[cfg(feature = "probabilistic")]
            crate::engine::ReadReply::SketchInfo { fields, single } => Self::SketchInfo {
                fields: smallvec::SmallVec::from_slice(fields),
                single,
            },
            crate::engine::ReadReply::StreamRange(page) => Self::StreamRange(page.detach()),
            crate::engine::ReadReply::StreamBatch(page) => Self::StreamBatch(page.detach()),
            crate::engine::ReadReply::GroupRead(page) => {
                Self::GroupRead(page.take().expect("reply present"))
            }
            crate::engine::ReadReply::ClaimRead(page) => {
                Self::ClaimRead(page.take().expect("reply present"))
            }
            crate::engine::ReadReply::StreamInfo(page) => {
                Self::StreamInfo(page.take().expect("reply present"))
            }
            crate::engine::ReadReply::Scan(page) => Self::Scan(std::mem::take(page)),
            crate::engine::ReadReply::Collection(page) => {
                Self::Collection(page.take().expect("reply present"))
            }
            crate::engine::ReadReply::HashPairs(page) => Self::HashPairs(
                page.rows
                    .iter()
                    .map(|(k, v)| (k.to_vec(), v.to_vec()))
                    .collect(),
            ),
            #[cfg(feature = "search")]
            crate::engine::ReadReply::Suggestion(page) => Self::Suggestion {
                rows: page
                    .hits
                    .iter()
                    .map(|hit| {
                        (
                            hit.text.to_vec(),
                            hit.score,
                            if page.payloads {
                                hit.payload.map(<[u8]>::to_vec)
                            } else {
                                None
                            },
                        )
                    })
                    .collect(),
                scores: page.scores,
                payloads: page.payloads,
            },
            crate::engine::ReadReply::DecimalPair(values) => {
                Self::DecimalPair(std::mem::take(values))
            }
            crate::engine::ReadReply::Lcs(page, with_length) => {
                Self::Lcs(page.take().expect("reply present"), with_length)
            }
            crate::engine::ReadReply::PendingSummary(page, _) => {
                Self::PendingSummary(page.take().expect("reply present"))
            }
            crate::engine::ReadReply::PendingRows(rows, _) => {
                Self::PendingRows(std::mem::take(rows))
            }
            crate::engine::ReadReply::Numbers { values, boolean } => Self::Numbers {
                values: smallvec::SmallVec::from_slice(values),
                boolean,
            },
            crate::engine::ReadReply::OptionalIntegers(values) => {
                Self::OptionalIntegers(values.iter().copied().collect())
            }
            crate::engine::ReadReply::IndexedValues(page) => {
                let mut bytes = Vec::with_capacity(if page.with_values {
                    page.rows.iter().map(|(_, value)| value.len()).sum()
                } else {
                    0
                });
                let spans = page
                    .rows
                    .iter()
                    .map(|(index, value)| {
                        let start = bytes.len();
                        if page.with_values {
                            bytes.extend_from_slice(value);
                        }
                        (*index, start..bytes.len())
                    })
                    .collect();
                Self::IndexedValues {
                    bytes,
                    spans,
                    with_values: page.with_values,
                }
            }
            crate::engine::ReadReply::GeoHits(page) => {
                use crate::engine::selection::GeoHit;
                let mut bytes =
                    Vec::with_capacity(page.rows.iter().map(|row| row.member.len()).sum());
                let hits = page
                    .rows
                    .iter()
                    .map(|row| {
                        let start = bytes.len();
                        bytes.extend_from_slice(row.member);
                        GeoHit {
                            member: start..bytes.len(),
                            score: row.score,
                            point: row.point,
                            distance: row.distance,
                        }
                    })
                    .collect();
                Self::GeoHits {
                    bytes,
                    hits,
                    scale: page.scale,
                    options: page.options,
                }
            }
            crate::engine::ReadReply::Coordinates(points) => {
                Self::Coordinates(smallvec::SmallVec::from_slice(points))
            }
            crate::engine::ReadReply::NumericFields(fields) => {
                Self::NumericFields(smallvec::SmallVec::from_slice(fields))
            }
            crate::engine::ReadReply::BorrowedScores(page) => {
                let mut bytes = Vec::with_capacity(page.rows.iter().map(|(m, _)| m.len()).sum());
                let spans = page
                    .rows
                    .iter()
                    .map(|(member, score)| {
                        let start = bytes.len();
                        bytes.extend_from_slice(member);
                        (start..bytes.len(), *score)
                    })
                    .collect();
                Self::BorrowedScores {
                    bytes,
                    spans,
                    flat: page.flat,
                }
            }
            crate::engine::ReadReply::Selection(page) => Self::Selection {
                key: page.key.map(Box::from),
                rows: page.take_rows(),
            },
            crate::engine::ReadReply::Status(s) => Self::Status(s),
            crate::engine::ReadReply::Null => Self::Null,
            crate::engine::ReadReply::Array(values) => Self::pack_array(
                values.iter().copied(),
                capacity,
                false,
                #[cfg(feature = "search")]
                None,
            ),
            crate::engine::ReadReply::Set(values) => Self::pack_array(
                values.iter().copied(),
                capacity,
                true,
                #[cfg(feature = "search")]
                None,
            ),
            #[cfg(feature = "search")]
            crate::engine::ReadReply::SearchIds(page) => Self::pack_array(
                page.names.iter().copied().map(Some),
                capacity,
                false,
                Some(page.meta),
            ),
            #[cfg(feature = "search")]
            crate::engine::ReadReply::LegacyDocuments(page) => {
                Self::LegacyDocuments(Box::new(page.take().expect("reply present")))
            }
            #[cfg(feature = "search")]
            crate::engine::ReadReply::SearchProjection(page) => {
                Self::SearchProjection(page.take().expect("reply present"))
            }
            #[cfg(feature = "search")]
            crate::engine::ReadReply::SearchProfile(page) => {
                let crate::search::profile::ProfileView {
                    result,
                    trace,
                    hybrid,
                    ..
                } = *page;
                Self::SearchProfile {
                    result: Box::new(Self::from_read(result, capacity)),
                    trace,
                    hybrid,
                }
            }
            #[cfg(feature = "search")]
            crate::engine::ReadReply::SearchStatusNames(names) => {
                Self::SearchStatusNames(names.iter().map(|name| name.to_vec()).collect())
            }
            #[cfg(feature = "search")]
            crate::engine::ReadReply::SearchPlan(text, lines) => {
                Self::SearchPlan(std::mem::take(text), lines)
            }
            #[cfg(feature = "search")]
            crate::engine::ReadReply::SearchSynonyms(terms) => Self::SearchSynonyms(
                terms
                    .iter()
                    .map(|(term, groups)| {
                        (
                            term.to_vec(),
                            groups.iter().map(|group| group.to_vec()).collect(),
                        )
                    })
                    .collect(),
            ),
            #[cfg(feature = "search")]
            crate::engine::ReadReply::Spell(page) => Self::Spell {
                rows: page
                    .rows
                    .iter()
                    .map(|(term, candidates)| {
                        (
                            term.clone(),
                            candidates
                                .iter()
                                .map(|(term, hits)| (term.to_vec(), *hits))
                                .collect(),
                        )
                    })
                    .collect(),
                full: page.full,
                documents: page.documents,
            },
            #[cfg(feature = "search")]
            crate::engine::ReadReply::Hybrid(page) => {
                Self::Hybrid(Box::new(page.take().expect("reply present")))
            }
            #[cfg(feature = "search")]
            crate::engine::ReadReply::SearchAggregate(page) => {
                Self::SearchAggregate(Box::new(page.take().expect("reply present")))
            }
            #[cfg(feature = "search")]
            crate::engine::ReadReply::SearchFields(page) => {
                Self::SearchFields(Box::new(std::mem::take(page)))
            }
        }
    }

    fn pack_array<'a>(
        values: impl ExactSizeIterator<Item = Option<&'a [u8]>>,
        capacity: usize,
        set: bool,
        #[cfg(feature = "search")] search: Option<crate::engine::SearchPageMeta>,
    ) -> Self {
        let mut bytes = Vec::with_capacity(if values.len() == 0 { 0 } else { capacity });
        let spans = values
            .map(|value| {
                value.map(|value| {
                    let start = bytes.len();
                    bytes.extend_from_slice(value);
                    start..bytes.len()
                })
            })
            .collect();
        Self::BulkArray {
            bytes,
            spans,
            set,
            #[cfg(feature = "search")]
            search,
        }
    }

    pub(super) fn into_lua(self, lua: &Lua, inner: RespVersion) -> omnilua::Result<Value> {
        match self {
            Self::Bulk(bytes) => read_item(lua, bytes.as_deref(), inner),
            #[cfg(feature = "timeseries")]
            Self::IntegerDouble(pair) => read_integer_double(lua, &pair, inner),
            #[cfg(feature = "timeseries")]
            Self::SeriesRows(rows) => read_series_rows(lua, &rows, inner),
            #[cfg(feature = "timeseries")]
            Self::SeriesAligned(page) => read_series_aligned(lua, &page, inner),
            #[cfg(feature = "timeseries")]
            Self::SeriesQuery(page) => read_series_query(lua, &page, inner),
            #[cfg(feature = "timeseries")]
            Self::SeriesInfo { bytes, fields } => {
                read_series_info(lua, &fields, |span| &bytes[span.clone()], inner)
            }
            #[cfg(feature = "json")]
            Self::JsonValues(page) => read_json_values(lua, &page, inner),
            #[cfg(feature = "json")]
            Self::JsonDocument(page) => read_json_document(lua, &page, inner),
            #[cfg(feature = "json")]
            Self::JsonRead(page) => page.into_lua(lua, inner),
            Self::Integer(n) => Ok(Value::Integer(n)),
            Self::Score(n) => read_score(lua, n, inner),
            Self::Scores(scores) => read_optional_scores(lua, &scores, inner),
            Self::RankScore(rank, score) => read_rank_score(lua, rank, score, inner),
            #[cfg(any(feature = "probabilistic", feature = "timeseries"))]
            Self::IntegerResults(values) => {
                let table = lua.create_table()?;
                for (i, value) in values.iter().enumerate() {
                    table.raw_set(
                        i + 1,
                        match value {
                            Ok(n) => Value::Integer(*n),
                            Err(e) => tag(lua, "err", e.as_bytes())?,
                        },
                    )?;
                }
                Ok(Value::Table(table))
            }
            Self::Unsigned(n) => read_unsigned(lua, n, inner),
            #[cfg(any(feature = "probabilistic", feature = "vector"))]
            Self::Boolean(b) => Ok(read_boolean(b, inner)),
            #[cfg(feature = "vector")]
            Self::VectorInfo(info) => read_vector_info(lua, &info, inner),
            #[cfg(feature = "vector")]
            Self::VectorEmbedding(values) => read_vector_embedding(lua, &values, inner),
            #[cfg(feature = "vector")]
            Self::VectorRaw(raw) => read_vector_raw(
                lua,
                &nazo_state::native::VectorRawRef {
                    encoding: raw.encoding,
                    data: &raw.data,
                    norm: raw.norm,
                    range: raw.range,
                },
                inner,
            ),
            #[cfg(feature = "vector")]
            Self::VectorLinks {
                bytes,
                rows,
                ends,
                scores,
            } => {
                let outer = lua.create_table()?;
                let mut start = 0;
                for (i, end) in ends.into_iter().enumerate() {
                    let layer = read_vector_hits(
                        lua,
                        rows[start..end].iter().map(|(member, score)| {
                            nazo_state::native::VectorHitRef {
                                member: &bytes[member.clone()],
                                score: *score,
                                attr: None,
                            }
                        }),
                        scores,
                        false,
                        inner,
                    )?;
                    outer.raw_set(i + 1, layer)?;
                    start = end;
                }
                Ok(Value::Table(outer))
            }
            #[cfg(feature = "vector")]
            Self::VectorHits {
                bytes,
                rows,
                scores,
                attributes,
            } => read_vector_hits(
                lua,
                rows.into_iter()
                    .map(|(member, score, attr)| nazo_state::native::VectorHitRef {
                        member: &bytes[member],
                        score,
                        attr: attr.map(|span| &bytes[span]),
                    }),
                scores,
                attributes,
                inner,
            ),
            #[cfg(feature = "probabilistic")]
            Self::SketchFlags { values, integer } => read_sketch_flags(
                lua,
                values
                    .iter()
                    .map(|value| value.as_ref().copied().map_err(|e| e.as_str())),
                integer,
                inner,
            ),
            #[cfg(feature = "probabilistic")]
            Self::SketchItems(rows) => read_sketch_items(lua, &rows, inner),
            #[cfg(feature = "probabilistic")]
            Self::SketchList {
                bytes,
                spans,
                with_count,
            } => read_sketch_list(
                lua,
                spans.into_iter().map(|(span, n)| (&bytes[span], n)),
                with_count,
            ),
            #[cfg(feature = "probabilistic")]
            Self::SketchChunk { cursor, data } => sketch_chunk(lua, cursor, data.as_deref(), inner),
            #[cfg(feature = "probabilistic")]
            Self::SketchDouble(n) => sketch_double(lua, n, inner),
            #[cfg(feature = "probabilistic")]
            Self::SketchDoubles(values) => sketch_doubles(lua, &values, inner),
            #[cfg(feature = "probabilistic")]
            Self::SketchInfo { fields, single } => read_sketch_info(lua, &fields, single, inner),
            Self::StreamRange(page) => read_stream_rows(lua, page.rows()),
            Self::GroupRead(page) => read_group_page(lua, &page, inner),
            Self::ClaimRead(page) => read_claim_page(lua, &page, inner),
            Self::StreamInfo(page) => read_stream_info(lua, &page, inner),
            Self::Scan(page) => read_scan(lua, &page, inner),
            Self::Collection(page) => read_collection(lua, &page, inner),
            Self::HashPairs(pairs) => {
                read_hash_pairs(lua, pairs.iter().map(|(k, v)| (k.as_slice(), v.as_slice())))
            }
            #[cfg(feature = "search")]
            Self::Suggestion {
                rows,
                scores,
                payloads,
            } => read_suggestions(
                lua,
                rows.iter()
                    .map(|(text, score, payload)| (text.as_slice(), *score, payload.as_deref())),
                scores,
                payloads,
                inner,
            ),
            Self::DecimalPair(values) => read_decimal_pair(lua, &values, inner),
            Self::Lcs(result, with_length) => read_lcs(lua, &result, with_length, inner),
            Self::StreamBatch(batch) => read_stream_batch(
                lua,
                batch
                    .rows()
                    .map(|(key, page)| (key, read_stream_rows(lua, page.rows()))),
                inner,
            ),
            Self::PendingSummary(page) => read_pending_summary(lua, &page, inner),
            Self::PendingRows(rows) => read_pending_rows(lua, &rows),
            Self::Numbers { values, boolean } => read_numbers(lua, &values, boolean, inner),
            Self::OptionalIntegers(values) => read_optional_integers(lua, &values, inner),
            Self::IndexedValues {
                bytes,
                spans,
                with_values,
            } => read_indexed(
                lua,
                spans
                    .into_iter()
                    .map(|(index, range)| (index, &bytes[range])),
                with_values,
                inner,
            ),
            Self::Coordinates(points) => read_coordinates(lua, &points, inner),
            Self::GeoHits {
                bytes,
                hits,
                scale,
                options,
            } => read_geo_hits(
                lua,
                hits.into_iter()
                    .map(|row| crate::engine::selection::GeoHit {
                        member: &bytes[row.member],
                        score: row.score,
                        point: row.point,
                        distance: row.distance,
                    }),
                scale,
                options,
                inner,
            ),
            Self::NumericFields(fields) => read_numeric_fields(lua, &fields, inner),
            Self::BorrowedScores { bytes, spans, flat } => read_scores(
                lua,
                None,
                spans.into_iter().map(|(span, score)| (&bytes[span], score)),
                flat,
                inner,
            ),
            Self::Selection { key, rows } => {
                read_selection(lua, key.as_deref(), rows.view(), inner)
            }
            Self::Status(s) => tag(lua, "ok", s),
            Self::Null => Ok(super::nested_null(inner)),
            Self::BulkArray {
                bytes,
                spans,
                set,
                #[cfg(feature = "search")]
                search,
            } => {
                let items = spans.into_iter().map(|span| span.map(|r| &bytes[r]));
                #[cfg(feature = "search")]
                if let Some(meta) = search {
                    return read_search_ids(lua, items, inner, meta);
                }
                if set {
                    return read_set(lua, items, inner);
                }
                read_array(lua, items, inner, None)
            }
            #[cfg(feature = "search")]
            Self::SearchAggregate(page) => read_aggregate(lua, &page, inner),
            #[cfg(feature = "search")]
            Self::Hybrid(page) => read_hybrid(lua, &page, inner),
            #[cfg(feature = "search")]
            Self::SearchProjection(page) => read_search_projection(lua, &page),
            #[cfg(feature = "search")]
            Self::SearchProfile {
                result,
                trace,
                hybrid,
            } => {
                let result = result.into_lua(lua, inner)?;
                read_search_profile(lua, result, &trace, hybrid, inner)
            }
            #[cfg(feature = "search")]
            Self::SearchStatusNames(names) => {
                read_status_names(lua, names.iter().map(Vec::as_slice), inner)
            }
            #[cfg(feature = "search")]
            Self::SearchPlan(text, lines) => read_search_plan(lua, &text, lines),
            #[cfg(feature = "search")]
            Self::SearchSynonyms(terms) => read_synonyms(
                lua,
                terms
                    .iter()
                    .map(|(term, groups)| (term.as_slice(), groups.iter().map(Vec::as_slice))),
                inner,
            ),
            #[cfg(feature = "search")]
            Self::Spell {
                rows,
                full,
                documents,
            } => read_spell(
                lua,
                rows.iter().map(|(term, candidates)| {
                    (
                        term.as_slice(),
                        candidates
                            .iter()
                            .map(|(term, hits)| (term.as_slice(), *hits)),
                    )
                }),
                full,
                documents,
                inner,
            ),
            #[cfg(feature = "search")]
            Self::LegacyDocuments(page) => read_legacy(lua, &page, inner),
            #[cfg(feature = "search")]
            Self::SearchFields(page) => read_search_fields(lua, &page, inner),
            Self::Encoded(wire) => super::nested_reply(lua, &wire, inner),
        }
    }
}

pub(super) fn read_to_lua(
    lua: &Lua,
    read: crate::engine::ReadReply<'_>,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    match read {
        crate::engine::ReadReply::Value { bytes, .. } => read_item(lua, bytes, inner),
        #[cfg(feature = "timeseries")]
        crate::engine::ReadReply::IntegerDouble(pair) => read_integer_double(lua, pair, inner),
        #[cfg(feature = "timeseries")]
        crate::engine::ReadReply::SeriesRows(rows) => read_series_rows(lua, rows, inner),
        #[cfg(feature = "timeseries")]
        crate::engine::ReadReply::SeriesAligned(page) => read_series_aligned(lua, page, inner),
        #[cfg(feature = "timeseries")]
        crate::engine::ReadReply::SeriesQuery(page) => read_series_query(lua, page, inner),
        #[cfg(feature = "timeseries")]
        crate::engine::ReadReply::SeriesInfo(page) => read_series_info(
            lua,
            page.as_ref().expect("reply present"),
            |bytes| *bytes,
            inner,
        ),
        #[cfg(feature = "json")]
        crate::engine::ReadReply::JsonValues(page) => read_json_values(lua, page, inner),
        #[cfg(feature = "json")]
        crate::engine::ReadReply::JsonDocument(page) => read_json_document(lua, &page, inner),
        #[cfg(feature = "json")]
        crate::engine::ReadReply::JsonRead(page) => read_json_projection(
            lua,
            page.array,
            page.extra,
            page.atoms.len(),
            |i| match &page.atoms[i] {
                crate::engine::JsonAtom::Scalar(scalar) => json_scalar(lua, *scalar, inner),
                crate::engine::JsonAtom::Keys(map) => {
                    read_array(lua, map.keys().map(|key| Some(key.as_bytes())), inner, None)
                }
            },
        ),
        crate::engine::ReadReply::Integer(n) => Ok(Value::Integer(n)),
        crate::engine::ReadReply::Score(n) => read_score(lua, n, inner),
        crate::engine::ReadReply::Scores(scores) => read_optional_scores(lua, scores, inner),
        crate::engine::ReadReply::RankScore(rank, score) => {
            read_rank_score(lua, rank, score, inner)
        }
        crate::engine::ReadReply::Unsigned(n) => read_unsigned(lua, n, inner),
        #[cfg(any(feature = "probabilistic", feature = "vector"))]
        crate::engine::ReadReply::Boolean(b) => Ok(read_boolean(b, inner)),
        #[cfg(feature = "vector")]
        crate::engine::ReadReply::VectorInfo(info) => read_vector_info(lua, info, inner),
        #[cfg(feature = "vector")]
        crate::engine::ReadReply::VectorEmbedding(values) => {
            read_vector_embedding(lua, values, inner)
        }
        #[cfg(feature = "vector")]
        crate::engine::ReadReply::VectorRaw(raw) => read_vector_raw(lua, raw, inner),
        #[cfg(feature = "vector")]
        crate::engine::ReadReply::VectorLinks(page) => {
            let outer = lua.create_table()?;
            for (i, layer) in page.layers.iter().enumerate() {
                outer.raw_set(
                    i + 1,
                    read_vector_hits(lua, layer.iter().copied(), page.scores, false, inner)?,
                )?;
            }
            Ok(Value::Table(outer))
        }
        #[cfg(feature = "vector")]
        crate::engine::ReadReply::VectorHits(page) => read_vector_hits(
            lua,
            page.rows.iter().copied(),
            page.scores,
            page.attributes,
            inner,
        ),
        #[cfg(feature = "probabilistic")]
        crate::engine::ReadReply::SketchFlags { values, kind } => {
            let converted = values
                .iter()
                .map(|value| kind.number(value).map_err(ToString::to_string));
            let table = lua.create_table()?;
            for (i, value) in converted.enumerate() {
                let value = read_sketch_flag(
                    lua,
                    value.as_ref().copied().map_err(|e| e.as_str()),
                    kind.integer(),
                    inner,
                )?;
                table.raw_set(i + 1, value)?;
            }
            Ok(Value::Table(table))
        }
        #[cfg(any(feature = "probabilistic", feature = "timeseries"))]
        crate::engine::ReadReply::IntegerResults { values, module } => {
            let table = lua.create_table()?;
            for (i, value) in values.iter().enumerate() {
                table.raw_set(
                    i + 1,
                    match value {
                        Ok(n) => Value::Integer(*n as i64),
                        Err(e) => tag(
                            lua,
                            "err",
                            crate::commands::integer_result_error(e, module).as_bytes(),
                        )?,
                    },
                )?;
            }
            Ok(Value::Table(table))
        }
        #[cfg(feature = "probabilistic")]
        crate::engine::ReadReply::SketchItems(rows) => read_sketch_items(lua, rows, inner),
        #[cfg(feature = "probabilistic")]
        crate::engine::ReadReply::SketchList { rows, with_count } => {
            read_sketch_list(lua, rows.iter().copied(), with_count)
        }

        #[cfg(feature = "probabilistic")]
        crate::engine::ReadReply::SketchChunk(chunk) => {
            sketch_chunk(lua, chunk.cursor, chunk.data, inner)
        }

        #[cfg(feature = "probabilistic")]
        crate::engine::ReadReply::SketchDouble(n) => sketch_double(lua, n, inner),
        #[cfg(feature = "probabilistic")]
        crate::engine::ReadReply::SketchDoubles(values) => sketch_doubles(lua, values, inner),

        #[cfg(feature = "probabilistic")]
        crate::engine::ReadReply::SketchInfo { fields, single } => {
            read_sketch_info(lua, fields, single, inner)
        }
        crate::engine::ReadReply::PendingSummary(page, _) => {
            read_pending_summary(lua, page.as_ref().expect("reply present"), inner)
        }
        crate::engine::ReadReply::PendingRows(rows, _) => read_pending_rows(lua, rows),
        crate::engine::ReadReply::GroupRead(page) => {
            read_group_page(lua, page.as_ref().expect("reply present"), inner)
        }
        crate::engine::ReadReply::ClaimRead(page) => {
            read_claim_page(lua, page.as_ref().expect("reply present"), inner)
        }
        crate::engine::ReadReply::StreamInfo(page) => {
            read_stream_info(lua, page.as_ref().expect("reply present"), inner)
        }
        crate::engine::ReadReply::Scan(page) => read_scan(lua, page, inner),
        crate::engine::ReadReply::Collection(page) => {
            read_collection(lua, page.as_ref().expect("reply present"), inner)
        }
        crate::engine::ReadReply::HashPairs(page) => {
            read_hash_pairs(lua, page.rows.iter().copied())
        }
        #[cfg(feature = "search")]
        crate::engine::ReadReply::Suggestion(page) => read_suggestions(
            lua,
            page.hits
                .iter()
                .map(|hit| (hit.text, hit.score, hit.payload)),
            page.scores,
            page.payloads,
            inner,
        ),
        crate::engine::ReadReply::DecimalPair(values) => read_decimal_pair(lua, values, inner),
        crate::engine::ReadReply::Lcs(page, with_length) => read_lcs(
            lua,
            page.as_ref().expect("reply present"),
            with_length,
            inner,
        ),
        crate::engine::ReadReply::StreamBatch(batch) => read_stream_batch(
            lua,
            batch.rows().map(|(key, page)| {
                (
                    key,
                    read_stream_rows(
                        lua,
                        page.rows().map(|(id, fields)| (id, fields.iter().copied())),
                    ),
                )
            }),
            inner,
        ),
        crate::engine::ReadReply::StreamRange(page) => read_stream_rows(
            lua,
            page.rows().map(|(id, fields)| (id, fields.iter().copied())),
        ),
        crate::engine::ReadReply::Numbers { values, boolean } => {
            read_numbers(lua, values, boolean, inner)
        }
        crate::engine::ReadReply::OptionalIntegers(values) => {
            read_optional_integers(lua, values, inner)
        }
        crate::engine::ReadReply::IndexedValues(page) => {
            read_indexed(lua, page.rows.iter().copied(), page.with_values, inner)
        }
        crate::engine::ReadReply::Coordinates(points) => read_coordinates(lua, points, inner),
        crate::engine::ReadReply::GeoHits(page) => read_geo_hits(
            lua,
            page.rows.iter().copied(),
            page.scale,
            page.options,
            inner,
        ),
        crate::engine::ReadReply::NumericFields(fields) => read_numeric_fields(lua, fields, inner),
        crate::engine::ReadReply::BorrowedScores(page) => {
            read_scores(lua, None, page.rows.iter().copied(), page.flat, inner)
        }
        crate::engine::ReadReply::Selection(page) => {
            read_selection(lua, page.key, page.rows.view(), inner)
        }
        crate::engine::ReadReply::Status(s) => tag(lua, "ok", s),
        crate::engine::ReadReply::Null => Ok(super::nested_null(inner)),
        crate::engine::ReadReply::Set(values) => read_set(lua, values.iter().copied(), inner),
        crate::engine::ReadReply::Array(values) => {
            read_array(lua, values.iter().copied(), inner, None)
        }
        #[cfg(feature = "search")]
        crate::engine::ReadReply::SearchIds(page) => {
            read_search_ids(lua, page.names.iter().copied().map(Some), inner, page.meta)
        }
        #[cfg(feature = "search")]
        crate::engine::ReadReply::LegacyDocuments(page) => {
            read_legacy(lua, page.as_ref().expect("reply present"), inner)
        }
        #[cfg(feature = "search")]
        crate::engine::ReadReply::SearchProjection(page) => {
            read_search_projection(lua, page.as_ref().expect("reply present"))
        }
        #[cfg(feature = "search")]
        crate::engine::ReadReply::SearchProfile(page) => {
            let crate::search::profile::ProfileView {
                result,
                trace,
                hybrid,
                ..
            } = *page;
            let result = read_to_lua(lua, result, inner)?;
            read_search_profile(lua, result, &trace, hybrid, inner)
        }
        #[cfg(feature = "search")]
        crate::engine::ReadReply::SearchStatusNames(names) => {
            read_status_names(lua, names.iter().copied(), inner)
        }
        #[cfg(feature = "search")]
        crate::engine::ReadReply::SearchPlan(text, lines) => read_search_plan(lua, text, lines),
        #[cfg(feature = "search")]
        crate::engine::ReadReply::SearchSynonyms(terms) => read_synonyms(
            lua,
            terms
                .iter()
                .map(|(term, groups)| (*term, groups.iter().copied())),
            inner,
        ),
        #[cfg(feature = "search")]
        crate::engine::ReadReply::Spell(page) => read_spell(
            lua,
            page.rows
                .iter()
                .map(|(term, candidates)| (term.as_slice(), candidates.iter().copied())),
            page.full,
            page.documents,
            inner,
        ),
        #[cfg(feature = "search")]
        crate::engine::ReadReply::Hybrid(page) => {
            read_hybrid(lua, page.as_ref().expect("reply present"), inner)
        }
        #[cfg(feature = "search")]
        crate::engine::ReadReply::SearchAggregate(page) => {
            read_aggregate(lua, page.as_ref().expect("reply present"), inner)
        }
        #[cfg(feature = "search")]
        crate::engine::ReadReply::SearchFields(page) => read_search_fields(lua, page, inner),
    }
}

#[cfg(feature = "search")]
fn read_search_ids<'a>(
    lua: &Lua,
    names: impl Iterator<Item = Option<&'a [u8]>>,
    inner: RespVersion,
    meta: crate::engine::SearchPageMeta,
) -> omnilua::Result<Value> {
    if inner == RespVersion::Resp2 {
        return read_array(lua, names, inner, Some(meta.total));
    }
    let results = lua.create_table()?;
    for (i, name) in names.enumerate() {
        let row = lua.create_table()?;
        row.raw_set(tag(lua, "ok", b"id")?, read_item(lua, name, inner)?)?;
        row.raw_set(tag(lua, "ok", b"values")?, lua.create_table()?)?;
        let wrapped = lua.create_table()?;
        wrapped.raw_set("map", row)?;
        results.raw_set(i + 1, wrapped)?;
    }
    search_map(lua, results, meta)
}

#[cfg(feature = "search")]
fn read_search_fields(
    lua: &Lua,
    page: &crate::engine::SearchFields,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let result = lua.create_table()?;
    if inner == RespVersion::Resp2 {
        result.raw_set(1, page.meta.total)?;
        for (i, (name, fields)) in page.rows().enumerate() {
            let values = lua.create_table()?;
            for (j, (key, value)) in fields.enumerate() {
                values.raw_set(2 * j + 1, lua.create_string(key)?)?;
                values.raw_set(2 * j + 2, read_item(lua, value, inner)?)?;
            }
            result.raw_set(2 * i + 2, lua.create_string(name)?)?;
            result.raw_set(2 * i + 3, values)?;
        }
        return Ok(Value::Table(result));
    }
    for (i, (name, fields)) in page.rows().enumerate() {
        let row = lua.create_table()?;
        row.raw_set(tag(lua, "ok", b"id")?, lua.create_string(name)?)?;
        let values = lua.create_table()?;
        for (key, value) in fields {
            values.raw_set(lua.create_string(key)?, read_item(lua, value, inner)?)?;
        }
        let attributes = lua.create_table()?;
        attributes.raw_set("map", values)?;
        row.raw_set(tag(lua, "ok", b"extra_attributes")?, attributes)?;
        row.raw_set(tag(lua, "ok", b"values")?, lua.create_table()?)?;
        let wrapped = lua.create_table()?;
        wrapped.raw_set("map", row)?;
        result.raw_set(i + 1, wrapped)?;
    }
    search_map(lua, result, page.meta)
}

#[cfg(feature = "search")]
fn search_map(
    lua: &Lua,
    results: omnilua::Table,
    meta: crate::engine::SearchPageMeta,
) -> omnilua::Result<Value> {
    // Same RESP3 Lua map/status shapes as frame_to_lua, but constructed
    // from the native search page instead of a wire frame.
    let map = lua.create_table()?;
    map.raw_set(tag(lua, "ok", b"attributes")?, lua.create_table()?)?;
    map.raw_set(
        tag(lua, "ok", b"format")?,
        tag(lua, "ok", if meta.expand { b"EXPAND" } else { b"STRING" })?,
    )?;
    map.raw_set(tag(lua, "ok", b"results")?, results)?;
    map.raw_set(tag(lua, "ok", b"total_results")?, meta.total)?;
    let warnings = lua.create_table()?;
    let mut i = 1;
    if meta.timed_out {
        warnings.raw_set(i, tag(lua, "ok", b"Timeout limit was reached")?)?;
        i += 1;
    }
    if meta.prefix_limited {
        warnings.raw_set(
            i,
            tag(lua, "ok", b"Max prefix expansions limit was reached")?,
        )?;
    }
    map.raw_set(tag(lua, "ok", b"warning")?, warnings)?;
    let root = lua.create_table()?;
    root.raw_set("map", map)?;
    Ok(Value::Table(root))
}

#[cfg(feature = "timeseries")]
fn read_series_info<'a, B>(
    lua: &Lua,
    page: &crate::commands::timeseries::SeriesInfo<B>,
    bytes: impl Fn(&B) -> &'a [u8],
    inner: RespVersion,
) -> omnilua::Result<Value> {
    use crate::commands::timeseries::{SERIES_CHUNK_NUMBERS, SERIES_INFO_NUMBERS};
    let modern = inner == RespVersion::Resp3;
    fn wrap(lua: &Lua, table: omnilua::Table, modern: bool) -> omnilua::Result<Value> {
        if modern {
            let wrapper = lua.create_table()?;
            wrapper.raw_set("map", table)?;
            Ok(Value::Table(wrapper))
        } else {
            Ok(Value::Table(table))
        }
    }
    let table = lua.create_table()?;
    let mut index = 1usize;
    let mut field = |name: &str, value: Value| -> omnilua::Result<()> {
        let name = tag(lua, "ok", name.as_bytes())?;
        if modern {
            table.raw_set(name, value)?;
        } else {
            table.raw_set(index, name)?;
            table.raw_set(index + 1, value)?;
            index += 2;
        }
        Ok(())
    };
    for (name, n) in SERIES_INFO_NUMBERS.into_iter().zip(page.numbers) {
        field(name, Value::Integer(n as i64))?;
    }
    field(
        "chunkType",
        tag(
            lua,
            "ok",
            if page.compressed {
                b"compressed"
            } else {
                b"uncompressed"
            },
        )?,
    )?;
    field(
        "duplicatePolicy",
        match page.duplicate {
            Some(v) => tag(lua, "ok", v.as_bytes())?,
            None => super::nested_null(inner),
        },
    )?;
    let labels = lua.create_table()?;
    for (i, (k, v)) in page.labels.iter().enumerate() {
        let key = lua.create_string(bytes(k))?;
        let value = lua.create_string(bytes(v))?;
        if modern {
            labels.raw_set(key, value)?;
        } else {
            let pair = lua.create_table()?;
            pair.raw_set(1, key)?;
            pair.raw_set(2, value)?;
            labels.raw_set(i + 1, pair)?;
        }
    }
    field("labels", wrap(lua, labels, modern)?)?;
    field(
        "sourceKey",
        match &page.source {
            Some(s) => Value::String(lua.create_string(bytes(s))?),
            None => super::nested_null(inner),
        },
    )?;
    let rules = lua.create_table()?;
    for (i, rule) in page.rules.iter().enumerate() {
        let name = lua.create_string(bytes(&rule.dest))?;
        let item = lua.create_table()?;
        let offset = if modern {
            0
        } else {
            item.raw_set(1, name.clone())?;
            1
        };
        item.raw_set(offset + 1, Value::Integer(rule.width as i64))?;
        let mut upper = smallvec::SmallVec::<[u8; 8]>::from_slice(bytes(&rule.aggregation));
        upper.make_ascii_uppercase();
        item.raw_set(offset + 2, tag(lua, "ok", &upper)?)?;
        item.raw_set(offset + 3, Value::Integer(rule.align as i64))?;
        if modern {
            rules.raw_set(name, item)?;
        } else {
            rules.raw_set(i + 1, item)?;
        }
    }
    field("rules", wrap(lua, rules, modern)?)?;
    field("ignoreMaxTimeDiff", Value::Integer(page.ignore.0 as i64))?;
    field(
        "ignoreMaxValDiff",
        if modern {
            super::nested_double(lua, page.ignore.1)?
        } else {
            Value::String(lua.create_string(page.ignore.1.to_string().as_bytes())?)
        },
    )?;
    if let Some((key, chunks)) = &page.debug {
        field("keySelfName", Value::String(lua.create_string(bytes(key))?))?;
        let rows = lua.create_table()?;
        for (i, chunk) in chunks.iter().enumerate() {
            let row = lua.create_table()?;
            for (j, (name, n)) in SERIES_CHUNK_NUMBERS
                .into_iter()
                .zip(chunk.numbers)
                .enumerate()
            {
                let name = tag(lua, "ok", name.as_bytes())?;
                if modern {
                    row.raw_set(name, Value::Integer(n))?;
                } else {
                    row.raw_set(j * 2 + 1, name)?;
                    row.raw_set(j * 2 + 2, Value::Integer(n))?;
                }
            }
            let name = tag(lua, "ok", b"bytesPerSample")?;
            let ratio = if modern {
                super::nested_double(lua, chunk.ratio)?
            } else {
                Value::String(
                    lua.create_string(
                        crate::commands::module_number::number_text(
                            chunk.ratio,
                            RespVersion::Resp3,
                        )
                        .as_bytes(),
                    )?,
                )
            };
            if modern {
                row.raw_set(name, ratio)?;
            } else {
                row.raw_set(9, name)?;
                row.raw_set(10, ratio)?;
            }
            rows.raw_set(i + 1, wrap(lua, row, modern)?)?;
        }
        field("Chunks", Value::Table(rows))?;
    }
    wrap(lua, table, modern)
}

#[cfg(feature = "timeseries")]
fn read_series_query(
    lua: &Lua,
    page: &crate::commands::timeseries::QueryPage,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    use crate::commands::timeseries::QuerySamples;
    let modern = inner == RespVersion::Resp3;
    let table = lua.create_table()?;
    fn map(lua: &Lua, table: omnilua::Table) -> omnilua::Result<Value> {
        let wrapper = lua.create_table()?;
        wrapper.raw_set("map", table)?;
        Ok(Value::Table(wrapper))
    }
    for (i, row) in page.rows.iter().enumerate() {
        let key = lua.create_string(&row.key)?;
        let record = lua.create_table()?;
        let labels = lua.create_table()?;
        for (j, (label, value)) in row.labels.iter().enumerate() {
            let name = lua.create_string(label)?;
            let val = match value {
                Some(value) => Value::String(lua.create_string(value)?),
                None => super::nested_null(inner),
            };
            if modern {
                labels.raw_set(name, val)?;
            } else {
                let pair = lua.create_table()?;
                pair.raw_set(1, name)?;
                pair.raw_set(2, val)?;
                labels.raw_set(j + 1, pair)?;
            }
        }
        let offset = if modern {
            record.raw_set(1, map(lua, labels)?)?;
            1
        } else {
            record.raw_set(1, key.clone())?;
            record.raw_set(2, labels)?;
            2
        };
        for (j, (name, vals)) in row.metadata.iter().enumerate() {
            let values = lua.create_table()?;
            for (k, val) in vals.iter().enumerate() {
                values.raw_set(k + 1, lua.create_string(val)?)?;
            }
            let meta = lua.create_table()?;
            meta.raw_set(lua.create_string(name)?, values)?;
            record.raw_set(offset + j + 1, map(lua, meta)?)?;
        }
        let data = match &row.samples {
            QuerySamples::Single(Some((t, n))) => read_integer_double(
                lua,
                &crate::engine::IntegerDouble {
                    integer: *t as i64,
                    double: *n,
                },
                inner,
            )?,
            QuerySamples::Single(None) => Value::Table(lua.create_table()?),
            QuerySamples::Rows(rows) => read_series_rows(lua, rows, inner)?,
            QuerySamples::Aligned(page) => read_series_aligned(lua, page, inner)?,
        };
        record.raw_set(offset + row.metadata.len() + 1, data)?;
        if modern {
            table.raw_set(key, record)?;
        } else {
            table.raw_set(i + 1, record)?;
        }
    }
    if modern {
        map(lua, table)
    } else {
        Ok(Value::Table(table))
    }
}

#[cfg(feature = "timeseries")]
fn read_series_rows(
    lua: &Lua,
    rows: &[nazo_state::native::timeseries::Sample],
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, &(t, n)) in rows.iter().enumerate() {
        table.raw_set(
            i + 1,
            read_integer_double(
                lua,
                &crate::engine::IntegerDouble {
                    integer: t as i64,
                    double: n,
                },
                inner,
            )?,
        )?;
    }
    Ok(Value::Table(table))
}
#[cfg(feature = "timeseries")]
fn series_number(lua: &Lua, number: f64, inner: RespVersion) -> omnilua::Result<Value> {
    match inner {
        RespVersion::Resp2 => tag(
            lua,
            "ok",
            crate::commands::module_number::number_text(number, inner).as_bytes(),
        ),
        RespVersion::Resp3 => super::nested_double(lua, number),
    }
}
#[cfg(feature = "timeseries")]
fn read_series_aligned(
    lua: &Lua,
    page: &crate::commands::timeseries::AlignedPage,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    let limit = page.limit.unwrap_or(usize::MAX).min(page.rows.len());
    if page.reverse {
        read_series_aligned_rows(
            lua,
            &table,
            page.rows.iter().rev().take(limit),
            page.nested,
            inner,
        )?;
    } else {
        read_series_aligned_rows(
            lua,
            &table,
            page.rows.iter().take(limit),
            page.nested,
            inner,
        )?;
    }
    Ok(Value::Table(table))
}

#[cfg(feature = "timeseries")]
fn read_series_aligned_rows<'a>(
    lua: &Lua,
    table: &omnilua::Table,
    rows: impl Iterator<Item = (&'a u64, &'a Vec<f64>)>,
    nested: bool,
    inner: RespVersion,
) -> omnilua::Result<()> {
    for (i, (&t, numbers)) in rows.enumerate() {
        let row = lua.create_table()?;
        row.raw_set(1, Value::Integer(t as i64))?;
        if nested {
            let values = lua.create_table()?;
            for (i, &n) in numbers.iter().enumerate() {
                values.raw_set(i + 1, series_number(lua, n, inner)?)?;
            }
            row.raw_set(2, values)?;
        } else {
            for (i, &n) in numbers.iter().enumerate() {
                row.raw_set(i + 2, series_number(lua, n, inner)?)?;
            }
        }
        table.raw_set(i + 1, row)?;
    }
    Ok(())
}
#[cfg(feature = "timeseries")]
fn read_integer_double(
    lua: &Lua,
    pair: &crate::engine::IntegerDouble,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    table.raw_set(1, Value::Integer(pair.integer))?;
    let value = series_number(lua, pair.double, inner)?;
    table.raw_set(2, value)?;
    Ok(Value::Table(table))
}

fn read_boolean(value: bool, inner: RespVersion) -> Value {
    match inner {
        RespVersion::Resp2 => Value::Integer(i64::from(value)),
        RespVersion::Resp3 => Value::Boolean(value),
    }
}

fn read_selection(
    lua: &Lua,
    key: Option<&[u8]>,
    rows: crate::engine::selection::SelectionRows<'_>,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    use crate::engine::selection::SelectionRows;
    match rows {
        SelectionRows::Items(values) => {
            let table = lua.create_table()?;
            for (i, value) in values.iter().enumerate() {
                table.raw_set(i + 1, lua.create_string(value)?)?;
            }
            wrap_selection(lua, key, table)
        }
        SelectionRows::Scores { values, flat } => read_scores(
            lua,
            key,
            values.iter().map(|(m, s)| (m.as_slice(), *s)),
            flat,
            inner,
        ),
    }
}

fn wrap_selection(lua: &Lua, key: Option<&[u8]>, table: omnilua::Table) -> omnilua::Result<Value> {
    if let Some(key) = key {
        let outer = lua.create_table()?;
        outer.raw_set(1, lua.create_string(key)?)?;
        outer.raw_set(2, table)?;
        Ok(Value::Table(outer))
    } else {
        Ok(Value::Table(table))
    }
}

fn read_scores<'a>(
    lua: &Lua,
    key: Option<&[u8]>,
    rows: impl Iterator<Item = (&'a [u8], f64)>,
    flat: bool,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    let mut at = 1;
    if flat && let Some(key) = key {
        table.raw_set(at, lua.create_string(key)?)?;
        at += 1;
    }
    for (member, score) in rows {
        let member = lua.create_string(member)?;
        let score = match inner {
            RespVersion::Resp2 => Value::String(
                lua.create_string(nazo_state::native::format_float(score).as_bytes())?,
            ),
            RespVersion::Resp3 => super::nested_double(lua, score)?,
        };
        if flat {
            table.raw_set(at, member)?;
            table.raw_set(at + 1, score)?;
            at += 2;
        } else {
            let row = lua.create_table()?;
            row.raw_set(1, member)?;
            row.raw_set(2, score)?;
            table.raw_set(at, row)?;
            at += 1;
        }
    }
    wrap_selection(lua, if flat { None } else { key }, table)
}

fn read_indexed<'a>(
    lua: &Lua,
    rows: impl Iterator<Item = (u64, &'a [u8])>,
    with_values: bool,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, (index, value)) in rows.enumerate() {
        let index = read_unsigned(lua, index, inner)?;
        if with_values {
            let row = lua.create_table()?;
            row.raw_set(1, index)?;
            row.raw_set(2, lua.create_string(value)?)?;
            table.raw_set(i + 1, row)?;
        } else {
            table.raw_set(i + 1, index)?;
        }
    }
    Ok(Value::Table(table))
}

fn coordinate(
    lua: &Lua,
    p: nazo_state::native::GeoPoint,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let row = lua.create_table()?;
    for (at, number) in [p.longitude, p.latitude].into_iter().enumerate() {
        let value = if inner == RespVersion::Resp3 {
            super::nested_double(lua, number)?
        } else {
            Value::String(lua.create_string(nazo_state::native::format_float(number).as_bytes())?)
        };
        row.raw_set(at + 1, value)?;
    }
    Ok(Value::Table(row))
}
fn read_geo_hits<'a>(
    lua: &Lua,
    hits: impl Iterator<Item = crate::engine::selection::GeoHit<&'a [u8]>>,
    scale: f64,
    options: crate::engine::selection::GeoOptions,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, hit) in hits.enumerate() {
        let member = lua.create_string(hit.member)?;
        if options.extra() == 0 {
            table.raw_set(i + 1, member)?;
            continue;
        }
        let row = lua.create_table()?;
        row.raw_set(1, member)?;
        let mut at = 2;
        if options.withdist {
            row.raw_set(
                at,
                lua.create_string(format!("{:.4}", hit.distance / scale).as_bytes())?,
            )?;
            at += 1;
        }
        if options.withhash {
            row.raw_set(at, Value::Integer(hit.score as i64))?;
            at += 1;
        }
        if options.withcoord {
            row.raw_set(at, coordinate(lua, hit.point, inner)?)?;
        }
        table.raw_set(i + 1, row)?;
    }
    Ok(Value::Table(table))
}
fn read_coordinates(
    lua: &Lua,
    points: &[Option<nazo_state::native::GeoPoint>],
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, &p) in points.iter().enumerate() {
        let value = if let Some(p) = p {
            coordinate(lua, p, inner)?
        } else {
            super::nested_null(inner)
        };
        table.raw_set(i + 1, value)?;
    }
    Ok(Value::Table(table))
}

#[cfg(feature = "probabilistic")]
fn read_sketch_flag(
    lua: &Lua,
    value: Result<i64, &str>,
    integer: bool,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    match value {
        Ok(n) if integer || inner == RespVersion::Resp2 => Ok(Value::Integer(n)),
        Ok(n) => Ok(read_boolean(n > 0, inner)),
        Err(e) => tag(lua, "err", e.as_bytes()),
    }
}
#[cfg(feature = "probabilistic")]
fn read_sketch_flags<'a>(
    lua: &Lua,
    values: impl Iterator<Item = Result<i64, &'a str>>,
    integer: bool,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, value) in values.enumerate() {
        table.raw_set(i + 1, read_sketch_flag(lua, value, integer, inner)?)?;
    }
    Ok(Value::Table(table))
}
#[cfg(feature = "probabilistic")]
fn read_sketch_items(
    lua: &Lua,
    rows: &[std::io::Result<Option<Vec<u8>>>],
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, row) in rows.iter().enumerate() {
        let value = match row {
            Ok(Some(item)) => {
                Value::String(lua.create_string(crate::commands::probabilistic::topk_member(item))?)
            }
            Ok(None) => super::nested_null(inner),
            Err(e) => tag(lua, "err", e.to_string().as_bytes())?,
        };
        table.raw_set(i + 1, value)?;
    }
    Ok(Value::Table(table))
}
#[cfg(feature = "probabilistic")]
fn read_sketch_list<'a>(
    lua: &Lua,
    rows: impl Iterator<Item = (&'a [u8], u32)>,
    with_count: bool,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, (item, n)) in rows.enumerate() {
        let value = lua.create_string(crate::commands::probabilistic::topk_member(item))?;
        if with_count {
            table.raw_set(i * 2 + 1, value)?;
            table.raw_set(i * 2 + 2, Value::Integer(i64::from(n)))?;
        } else {
            table.raw_set(i + 1, value)?;
        }
    }
    Ok(Value::Table(table))
}
#[cfg(feature = "vector")]
fn read_vector_hits<'a>(
    lua: &Lua,
    rows: impl Iterator<Item = nazo_state::native::VectorHitRef<'a>>,
    scores: bool,
    attributes: bool,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    let map = inner == RespVersion::Resp3 && (scores || attributes);
    let mut i = 1;
    for hit in rows {
        let member = lua.create_string(hit.member)?;
        let score = if scores {
            Some(if inner == RespVersion::Resp3 {
                super::nested_double(lua, hit.score)?
            } else {
                Value::String(
                    lua.create_string(nazo_state::native::format_float(hit.score).as_bytes())?,
                )
            })
        } else {
            None
        };
        let attr = if attributes {
            Some(match hit.attr {
                Some(a) => Value::String(lua.create_string(a)?),
                None => super::nested_null(inner),
            })
        } else {
            None
        };
        if map {
            let value = match (score, attr) {
                (Some(s), Some(a)) => {
                    let pair = lua.create_table()?;
                    pair.raw_set(1, s)?;
                    pair.raw_set(2, a)?;
                    Value::Table(pair)
                }
                (Some(v), None) | (None, Some(v)) => v,
                (None, None) => unreachable!(),
            };
            table.raw_set(member, value)?;
        } else {
            table.raw_set(i, member)?;
            i += 1;
            if let Some(v) = score {
                table.raw_set(i, v)?;
                i += 1;
            }
            if let Some(v) = attr {
                table.raw_set(i, v)?;
                i += 1;
            }
        }
    }
    if map {
        let wrapper = lua.create_table()?;
        wrapper.raw_set("map", table)?;
        Ok(Value::Table(wrapper))
    } else {
        Ok(Value::Table(table))
    }
}
#[cfg(feature = "vector")]
fn read_vector_number(lua: &Lua, number: f64, inner: RespVersion) -> omnilua::Result<Value> {
    if inner == RespVersion::Resp3 {
        super::nested_double(lua, number)
    } else {
        Ok(Value::String(lua.create_string(
            nazo_state::native::format_float(number).as_bytes(),
        )?))
    }
}
#[cfg(feature = "vector")]
fn read_vector_embedding(lua: &Lua, values: &[f32], inner: RespVersion) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, &number) in values.iter().enumerate() {
        table.raw_set(i + 1, read_vector_number(lua, f64::from(number), inner)?)?;
    }
    Ok(Value::Table(table))
}
#[cfg(feature = "vector")]
fn read_vector_raw(
    lua: &Lua,
    raw: &nazo_state::native::VectorRawRef<'_>,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    table.raw_set(1, tag(lua, "ok", raw.encoding.name().as_bytes())?)?;
    table.raw_set(2, lua.create_string(raw.data)?)?;
    table.raw_set(3, read_vector_number(lua, f64::from(raw.norm), inner)?)?;
    if raw.encoding == nazo_state::native::Quantization::Q8 {
        table.raw_set(4, read_vector_number(lua, f64::from(raw.range), inner)?)?;
    }
    Ok(Value::Table(table))
}

#[cfg(feature = "vector")]
fn read_vector_info(
    lua: &Lua,
    info: &nazo_state::native::VectorInfo,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    let quant = tag(lua, "ok", info.encoding.name().as_bytes())?;
    if inner == RespVersion::Resp3 {
        table.raw_set(tag(lua, "ok", b"quant-type")?, quant)?;
        for (name, number) in crate::commands::vector::vector_info_numbers(info) {
            table.raw_set(
                tag(lua, "ok", name.as_bytes())?,
                Value::Integer(number as i64),
            )?;
        }
        let wrapper = lua.create_table()?;
        wrapper.raw_set("map", table)?;
        Ok(Value::Table(wrapper))
    } else {
        table.raw_set(1, tag(lua, "ok", b"quant-type")?)?;
        table.raw_set(2, quant)?;
        for (i, (name, number)) in crate::commands::vector::vector_info_numbers(info)
            .into_iter()
            .enumerate()
        {
            table.raw_set(2 * i + 3, tag(lua, "ok", name.as_bytes())?)?;
            table.raw_set(2 * i + 4, Value::Integer(number as i64))?;
        }
        Ok(Value::Table(table))
    }
}
#[cfg(feature = "probabilistic")]
fn sketch_chunk(
    lua: &Lua,
    cursor: i64,
    data: Option<&[u8]>,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    table.raw_set(1, Value::Integer(cursor))?;
    let value = match data {
        Some(bytes) => Value::String(lua.create_string(bytes)?),
        None => super::nested_null(inner),
    };
    table.raw_set(2, value)?;
    Ok(Value::Table(table))
}
#[cfg(feature = "probabilistic")]
fn sketch_double(lua: &Lua, n: f64, inner: RespVersion) -> omnilua::Result<Value> {
    if inner == RespVersion::Resp3 {
        super::nested_double(lua, n)
    } else {
        Ok(Value::String(
            lua.create_string(
                crate::commands::module_number::number_text(
                    if n == 0. { 0. } else { n },
                    RespVersion::Resp3,
                )
                .as_bytes(),
            )?,
        ))
    }
}
#[cfg(feature = "probabilistic")]
fn sketch_doubles(lua: &Lua, values: &[f64], inner: RespVersion) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, &n) in values.iter().enumerate() {
        table.raw_set(i + 1, sketch_double(lua, n, inner)?)?;
    }
    Ok(Value::Table(table))
}
#[cfg(feature = "probabilistic")]
fn read_sketch_info(
    lua: &Lua,
    fields: &[(&str, Option<crate::engine::NumberValue>)],
    single: bool,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, &(name, value)) in fields.iter().enumerate() {
        let value = match value {
            Some(crate::engine::NumberValue::Unsigned(n)) => Value::Integer(n as i64),
            Some(crate::engine::NumberValue::Double(n)) => sketch_double(lua, n, inner)?,
            None => super::nested_null(inner),
        };
        if inner == RespVersion::Resp3 {
            table.raw_set(tag(lua, "ok", name.as_bytes())?, value)?;
        } else if single {
            table.raw_set(i + 1, value)?;
        } else {
            table.raw_set(i * 2 + 1, tag(lua, "ok", name.as_bytes())?)?;
            table.raw_set(i * 2 + 2, value)?;
        }
    }
    if inner == RespVersion::Resp3 {
        let wrapper = lua.create_table()?;
        wrapper.raw_set("map", table)?;
        Ok(Value::Table(wrapper))
    } else {
        Ok(Value::Table(table))
    }
}

fn read_numeric_fields(
    lua: &Lua,
    fields: &[(&[u8], crate::engine::NumberValue)],
    inner: RespVersion,
) -> omnilua::Result<Value> {
    use crate::engine::NumberValue;
    let table = lua.create_table()?;
    for (i, &(name, value)) in fields.iter().enumerate() {
        let value = match value {
            NumberValue::Unsigned(n) => read_unsigned(lua, n, inner)?,
            NumberValue::Double(n) if inner == RespVersion::Resp3 => super::nested_double(lua, n)?,
            NumberValue::Double(n) => {
                Value::String(lua.create_string(nazo_state::native::format_float(n).as_bytes())?)
            }
        };
        if inner == RespVersion::Resp3 {
            table.raw_set(lua.create_string(name)?, value)?;
        } else {
            table.raw_set(i * 2 + 1, lua.create_string(name)?)?;
            table.raw_set(i * 2 + 2, value)?;
        }
    }
    if inner == RespVersion::Resp3 {
        let wrapper = lua.create_table()?;
        wrapper.raw_set("map", table)?;
        Ok(Value::Table(wrapper))
    } else {
        Ok(Value::Table(table))
    }
}

fn read_score(lua: &Lua, score: f64, inner: RespVersion) -> omnilua::Result<Value> {
    if inner == RespVersion::Resp3 {
        super::nested_double(lua, score)
    } else {
        Ok(Value::String(lua.create_string(
            nazo_state::native::format_float(score).as_bytes(),
        )?))
    }
}

fn read_optional_scores(
    lua: &Lua,
    scores: &[Option<f64>],
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, score) in scores.iter().enumerate() {
        let value = match score {
            Some(score) => read_score(lua, *score, inner)?,
            None => super::nested_null(inner),
        };
        table.raw_set(i + 1, value)?;
    }
    Ok(Value::Table(table))
}
fn read_rank_score(lua: &Lua, rank: i64, score: f64, inner: RespVersion) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    table.raw_set(1, rank)?;
    table.raw_set(2, read_score(lua, score, inner)?)?;
    Ok(Value::Table(table))
}
fn read_unsigned(lua: &Lua, n: u64, inner: RespVersion) -> omnilua::Result<Value> {
    if let Ok(n) = i64::try_from(n) {
        return Ok(Value::Integer(n));
    }
    let text = n.to_string();
    if inner == RespVersion::Resp3 {
        tag(lua, "big_number", text.as_bytes())
    } else {
        Ok(Value::String(lua.create_string(text.as_bytes())?))
    }
}

fn read_collection(
    lua: &Lua,
    page: &crate::commands::collections::CollectionPage,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    match page.marker() {
        b'~' => read_set(lua, page.items().map(Some), inner),
        b'%' => {
            let map = lua.create_table()?;
            let mut items = page.items();
            while let Some(key) = items.next() {
                let value = items.next().expect("field and value");
                map.raw_set(lua.create_string(key)?, lua.create_string(value)?)?;
            }
            let result = lua.create_table()?;
            result.raw_set("map", map)?;
            Ok(Value::Table(result))
        }
        _ => read_array(lua, page.items().map(Some), inner, None),
    }
}

fn read_set<'a>(
    lua: &Lua,
    values: impl Iterator<Item = Option<&'a [u8]>>,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    if inner == RespVersion::Resp2 {
        return read_array(lua, values, inner, None);
    }
    let table = lua.create_table()?;
    for value in values.flatten() {
        table.raw_set(lua.create_string(value)?, true)?;
    }
    let result = lua.create_table()?;
    result.raw_set("set", table)?;
    Ok(Value::Table(result))
}

fn read_optional_integers(
    lua: &Lua,
    values: &[Option<i64>],
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (index, &value) in values.iter().enumerate() {
        table.raw_set(
            index + 1,
            value.map_or_else(|| super::nested_null(inner), Value::Integer),
        )?;
    }
    Ok(Value::Table(table))
}

fn read_numbers(
    lua: &Lua,
    values: &[i64],
    boolean: bool,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, &value) in values.iter().enumerate() {
        let value = if boolean {
            read_boolean(value != 0, inner)
        } else {
            Value::Integer(value)
        };
        table.raw_set(i + 1, value)?;
    }
    Ok(Value::Table(table))
}

#[cfg(feature = "json")]
fn json_scalar(
    lua: &Lua,
    scalar: crate::engine::JsonScalar,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    use crate::engine::JsonScalar::*;
    match scalar {
        Null => Ok(super::nested_null(inner)),
        Integer(n) => Ok(Value::Integer(n)),
        Text(value) => read_item(lua, Some(value), inner),
    }
}

#[cfg(feature = "json")]
fn read_json_projection(
    lua: &Lua,
    array: bool,
    extra: bool,
    count: usize,
    mut read: impl FnMut(usize) -> omnilua::Result<Value>,
) -> omnilua::Result<Value> {
    let value = if array {
        let table = lua.create_table()?;
        for i in 0..count {
            table.raw_set(i + 1, read(i)?)?;
        }
        Value::Table(table)
    } else {
        read(0)?
    };
    if extra {
        let table = lua.create_table()?;
        table.raw_set(1, value)?;
        Ok(Value::Table(table))
    } else {
        Ok(value)
    }
}

#[cfg(feature = "json")]
fn json_tree(
    lua: &Lua,
    value: &serde_json::Value,
    structured: bool,
    markers: bool,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    match value {
        serde_json::Value::Number(n) => {
            if let Some(integer) = n.as_i64() {
                return Ok(Value::Integer(integer));
            }
            let number = n
                .as_f64()
                .ok_or_else(|| invalid("invalid JSON numeric reply"))?;
            if inner == RespVersion::Resp3 {
                super::nested_double(lua, number)
            } else {
                read_item(
                    lua,
                    Some(nazo_state::native::format_float(number).as_bytes()),
                    inner,
                )
            }
        }
        serde_json::Value::String(text) => read_item(lua, Some(text.as_bytes()), inner),
        serde_json::Value::Bool(value) if markers => {
            tag(lua, "ok", if *value { b"true" } else { b"false" })
        }
        serde_json::Value::Bool(value) if structured => Ok(Value::Boolean(*value)),
        serde_json::Value::Array(values) if structured => {
            let table = lua.create_table()?;
            if markers {
                table.raw_set(1, tag(lua, "ok", b"[")?)?;
            }
            for (i, value) in values.iter().enumerate() {
                table.raw_set(
                    i + 1 + usize::from(markers),
                    json_tree(lua, value, structured, markers, inner)?,
                )?;
            }
            Ok(Value::Table(table))
        }
        serde_json::Value::Object(values) if markers => {
            let table = lua.create_table()?;
            table.raw_set(1, tag(lua, "ok", b"{")?)?;
            for (i, (key, value)) in values.iter().enumerate() {
                table.raw_set(2 + 2 * i, lua.create_string(key.as_bytes())?)?;
                table.raw_set(
                    3 + 2 * i,
                    json_tree(lua, value, structured, markers, inner)?,
                )?;
            }
            Ok(Value::Table(table))
        }
        serde_json::Value::Object(values) if structured => {
            let map = lua.create_table()?;
            for (key, value) in values {
                map.raw_set(
                    lua.create_string(key.as_bytes())?,
                    json_tree(lua, value, structured, markers, inner)?,
                )?;
            }
            let table = lua.create_table()?;
            table.raw_set("map", map)?;
            Ok(Value::Table(table))
        }
        _ => Ok(super::nested_null(inner)),
    }
}

#[cfg(feature = "json")]
fn read_json_values(
    lua: &Lua,
    page: &crate::engine::JsonValues,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    if !page.array {
        return json_tree(
            lua,
            page.values
                .first()
                .and_then(Option::as_ref)
                .unwrap_or(&serde_json::Value::Null),
            page.expanded,
            false,
            inner,
        );
    }
    let table = lua.create_table()?;
    for (i, value) in page.values.iter().enumerate() {
        table.raw_set(
            i + 1,
            json_tree(
                lua,
                value.as_ref().unwrap_or(&serde_json::Value::Null),
                page.expanded,
                false,
                inner,
            )?,
        )?;
    }
    Ok(Value::Table(table))
}

#[cfg(feature = "json")]
fn read_json_document(
    lua: &Lua,
    page: &crate::engine::JsonDocumentPage<'_>,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    use crate::engine::{JsonDocumentItem, JsonDocumentLayout};
    let markers = matches!(page.layout, JsonDocumentLayout::Resp { .. });
    let convert = |item: &JsonDocumentItem<'_>| match item {
        JsonDocumentItem::Borrowed(value) => json_tree(lua, value, true, markers, inner),
        JsonDocumentItem::Owned(value) => json_tree(lua, value, true, markers, inner),
        JsonDocumentItem::Text(text) => read_item(lua, Some(text), inner),
    };
    let make_group = |group: &[JsonDocumentItem<'_>]| -> omnilua::Result<Value> {
        if matches!(page.layout, JsonDocumentLayout::Resp { array: false }) {
            return group.first().map_or(Ok(super::nested_null(inner)), convert);
        }
        let table = lua.create_table()?;
        for (i, item) in group.iter().enumerate() {
            table.raw_set(i + 1, convert(item)?)?;
        }
        Ok(Value::Table(table))
    };
    if matches!(page.layout, JsonDocumentLayout::Resp { .. }) {
        return page
            .groups
            .first()
            .map_or(Ok(super::nested_null(inner)), |group| make_group(group));
    }
    let table = lua.create_table()?;
    for (i, group) in page.groups.iter().enumerate() {
        table.raw_set(i + 1, make_group(group)?)?;
    }
    Ok(Value::Table(table))
}

fn read_item(lua: &Lua, bytes: Option<&[u8]>, inner: RespVersion) -> omnilua::Result<Value> {
    match bytes {
        Some(bytes) => lua.create_string(bytes).map(Value::String),
        None => Ok(super::nested_null(inner)),
    }
}

fn read_array<'a>(
    lua: &Lua,
    items: impl Iterator<Item = Option<&'a [u8]>>,
    inner: RespVersion,
    leading: Option<i64>,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    if let Some(value) = leading {
        table.raw_set(1, value)?;
    }
    let start = 1 + usize::from(leading.is_some());
    for (offset, value) in items.enumerate() {
        table.raw_set(offset + start, read_item(lua, value, inner)?)?;
    }
    Ok(Value::Table(table))
}

pub(super) fn write(
    out: &mut Vec<u8>,
    client: RespVersion,
    inner: RespVersion,
    value: Value,
) -> omnilua::Result<()> {
    write_value(out, client, inner, value, 0, &mut 0)
}

fn write_value(
    out: &mut Vec<u8>,
    version: RespVersion,
    inner: RespVersion,
    value: Value,
    depth: usize,
    items: &mut usize,
) -> omnilua::Result<()> {
    *items += 1;
    if depth > 16 || *items > 1024 || out.len() > MAX_BYTES {
        return Err(invalid("script reply exceeds limits"));
    }
    match value {
        Value::Boolean(b) if inner == RespVersion::Resp3 && version == RespVersion::Resp3 => {
            out.extend_from_slice(if b { b"#t\r\n" } else { b"#f\r\n" });
        }
        Value::Nil => out.extend_from_slice(resp::nil(version)),
        Value::Boolean(false) if inner == RespVersion::Resp2 => {
            out.extend_from_slice(resp::nil(version))
        }
        Value::Boolean(b) => resp::int(out, i64::from(b)),
        Value::Integer(i) => resp::int(out, i),
        Value::Number(n) => resp::int(
            out,
            if (i64::MIN as f64..-(i64::MIN as f64)).contains(&n) {
                n as i64
            } else {
                i64::MIN
            },
        ),
        Value::String(s) => {
            let bytes = s.as_bytes()?;
            if bytes.len().saturating_add(out.len()) > MAX_BYTES {
                return Err(invalid("script reply exceeds byte limit"));
            }
            resp::bulk(out, Some(&bytes));
        }
        Value::Table(t) => {
            if let Value::String(s) = t.raw_get("err")? {
                line(out, b"-", &s.as_bytes()?);
            } else if let Value::String(s) = t.raw_get("ok")? {
                line(out, b"+", &s.as_bytes()?);
            } else if let Value::String(big) = t.raw_get("big_number")? {
                let bytes = big.as_bytes()?;
                if version == RespVersion::Resp3 {
                    line(out, b"(", &bytes);
                } else {
                    resp::bulk(out, Some(&bytes));
                }
            } else if let Value::Table(data) = t.raw_get("verbatim_string")? {
                let format: omnilua::LuaString = data.raw_get("format")?;
                let text: omnilua::LuaString = data.raw_get("string")?;
                let bytes = text.as_bytes()?;
                if version == RespVersion::Resp3 {
                    let format = format.as_bytes()?;
                    if format.len() != 3 {
                        return Err(invalid("verbatim reply format must have 3 bytes"));
                    }
                    out.extend_from_slice(resp::numeric_line(
                        &mut [0; 24],
                        b'=',
                        (bytes.len() + 4) as i64,
                    ));
                    out.extend_from_slice(&format);
                    out.push(b':');
                    out.extend_from_slice(&bytes);
                    out.extend_from_slice(b"\r\n");
                } else {
                    resp::bulk(out, Some(&bytes));
                }
            } else if let Some(number) = match t.raw_get("double")? {
                Value::Integer(i) => Some(i as f64),
                Value::Number(n) => Some(n),
                _ => None,
            } {
                let number = nazo_state::native::format_float(number);
                if version == RespVersion::Resp3 {
                    line(out, b",", number.as_bytes());
                } else {
                    resp::bulk(out, Some(number.as_bytes()));
                }
            } else if let Value::Table(map) = t.raw_get("map")? {
                write_pairs(out, version, inner, map, false, depth, items)?;
            } else if let Value::Table(set) = t.raw_get("set")? {
                write_pairs(out, version, inner, set, true, depth, items)?;
            } else {
                let mut values = Vec::new();
                for i in 1..=1025 {
                    let v: Value = t.raw_get(i)?;
                    if matches!(v, Value::Nil) {
                        break;
                    }
                    values.push(v);
                }
                if values.len() > 1024 - *items {
                    return Err(invalid("script reply exceeds item limit"));
                }
                out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', values.len() as i64));
                for v in values {
                    write_value(out, version, inner, v, depth + 1, items)?;
                }
            }
        }
        _ => return Err(invalid("unsupported script return value")),
    }
    if out.len() > MAX_BYTES {
        return Err(invalid("script reply exceeds byte limit"));
    }
    Ok(())
}

fn write_pairs(
    out: &mut Vec<u8>,
    version: RespVersion,
    inner: RespVersion,
    table: omnilua::Table,
    set: bool,
    depth: usize,
    items: &mut usize,
) -> omnilua::Result<()> {
    let multiplier = if set { 1 } else { 2 };
    let mut pairs = Vec::new();
    for pair in table.raw_pairs_iter()? {
        if pairs.len() >= (1024 - *items) / multiplier {
            return Err(invalid("script reply exceeds item limit"));
        }
        pairs.push(pair?);
    }
    let (kind, length) = match (version, set) {
        (RespVersion::Resp3, true) => (b'~', pairs.len()),
        (RespVersion::Resp3, false) => (b'%', pairs.len()),
        (RespVersion::Resp2, _) => (b'*', pairs.len() * multiplier),
    };
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], kind, length as i64));
    for (key, value) in pairs {
        write_value(out, version, inner, key, depth + 1, items)?;
        if !set {
            write_value(out, version, inner, value, depth + 1, items)?;
        }
    }
    Ok(())
}

fn read_stream_rows<'a>(
    lua: &Lua,
    rows: impl Iterator<Item = (&'a [u8], impl Iterator<Item = &'a [u8]>)>,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, (id, fields)) in rows.enumerate() {
        let row = lua.create_table()?;
        row.raw_set(1, lua.create_string(id)?)?;
        let values = lua.create_table()?;
        for (j, field) in fields.enumerate() {
            values.raw_set(j + 1, lua.create_string(field)?)?;
        }
        row.raw_set(2, values)?;
        table.raw_set(i + 1, row)?;
    }
    Ok(Value::Table(table))
}

fn read_pending_summary(
    lua: &Lua,
    page: &nazo_state::native::PendingSummary,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    table.raw_set(1, page.count as i64)?;
    table.raw_set(2, read_item(lua, page.first.as_deref(), inner)?)?;
    table.raw_set(3, read_item(lua, page.last.as_deref(), inner)?)?;
    if page.count == 0 {
        table.raw_set(4, super::nested_null(inner))?;
    } else {
        let consumers = lua.create_table()?;
        for (i, (name, count)) in page.consumers.iter().enumerate() {
            let pair = lua.create_table()?;
            pair.raw_set(1, lua.create_string(name)?)?;
            pair.raw_set(2, lua.create_string(count.to_string().as_bytes())?)?;
            consumers.raw_set(i + 1, pair)?;
        }
        table.raw_set(4, consumers)?;
    }
    Ok(Value::Table(table))
}

fn read_pending_rows(
    lua: &Lua,
    rows: &[nazo_state::native::PendingEntry],
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, row) in rows.iter().enumerate() {
        let item = lua.create_table()?;
        item.raw_set(1, lua.create_string(&row.id)?)?;
        item.raw_set(2, lua.create_string(&row.consumer)?)?;
        item.raw_set(3, row.idle_ms)?;
        item.raw_set(4, row.deliveries.min(i64::MAX as u64) as i64)?;
        table.raw_set(i + 1, item)?;
    }
    Ok(Value::Table(table))
}

fn read_stream_batch<'a>(
    lua: &Lua,
    streams: impl Iterator<Item = (&'a [u8], omnilua::Result<Value>)>,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (index, (key, rows)) in streams.enumerate() {
        if inner == RespVersion::Resp3 {
            table.raw_set(lua.create_string(key)?, rows?)?;
        } else {
            let pair = lua.create_table()?;
            pair.raw_set(1, lua.create_string(key)?)?;
            pair.raw_set(2, rows?)?;
            table.raw_set(index + 1, pair)?;
        }
    }
    if inner == RespVersion::Resp3 {
        let tagged = lua.create_table()?;
        tagged.raw_set("map", table)?;
        Ok(Value::Table(tagged))
    } else {
        Ok(Value::Table(table))
    }
}

fn read_group_rows<'a>(
    lua: &Lua,
    rows: impl Iterator<Item = crate::commands::groups::projected::GroupRowView<'a>>,
    bytes: impl Fn(&std::ops::Range<usize>) -> &'a [u8],
    just_id: bool,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, row) in rows.enumerate() {
        if just_id {
            table.raw_set(i + 1, lua.create_string(row.id)?)?;
            continue;
        }
        let item = lua.create_table()?;
        item.raw_set(1, lua.create_string(row.id)?)?;
        if let Some(fields) = row.fields {
            let values = lua.create_table()?;
            for (j, field) in fields.iter().enumerate() {
                values.raw_set(j + 1, lua.create_string(bytes(field))?)?;
            }
            item.raw_set(2, values)?;
        } else {
            item.raw_set(2, super::nested_null(inner))?;
        }
        if let Some((idle, deliveries)) = row.claim {
            item.raw_set(3, idle.min(i64::MAX as u64) as i64)?;
            item.raw_set(4, deliveries.min(i64::MAX as u64) as i64)?;
        }
        table.raw_set(i + 1, item)?;
    }
    Ok(Value::Table(table))
}

fn read_group_page(
    lua: &Lua,
    page: &crate::commands::groups::projected::GroupPage,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    read_stream_batch(
        lua,
        page.streams().map(|(key, rows)| {
            (
                key,
                read_group_rows(lua, rows, |span| page.bytes(span), false, inner),
            )
        }),
        inner,
    )
}
fn read_claim_page(
    lua: &Lua,
    page: &crate::commands::groups::projected::ClaimPage,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let rows = read_group_rows(
        lua,
        page.rows(),
        |span| page.bytes(span),
        page.just_id,
        inner,
    )?;
    let Some(cursor) = page.cursor() else {
        return Ok(rows);
    };
    let table = lua.create_table()?;
    table.raw_set(1, lua.create_string(cursor)?)?;
    table.raw_set(2, rows)?;
    let deleted = lua.create_table()?;
    for (i, id) in page.deleted_ids().enumerate() {
        deleted.raw_set(i + 1, lua.create_string(id)?)?;
    }
    table.raw_set(3, deleted)?;
    Ok(Value::Table(table))
}

fn read_stream_info(
    lua: &Lua,
    page: &crate::commands::groups::info_projected::InfoPage,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    use crate::commands::groups::info_projected::InfoAtom;
    fn walk<'a>(
        lua: &Lua,
        atoms: &mut impl Iterator<Item = &'a InfoAtom>,
        bytes: &[u8],
        inner: RespVersion,
    ) -> omnilua::Result<Value> {
        match atoms
            .next()
            .ok_or_else(|| super::invalid("invalid stream info projection"))?
        {
            InfoAtom::Array(n) => {
                let table = lua.create_table()?;
                for i in 1..=*n {
                    table.raw_set(i, walk(lua, atoms, bytes, inner)?)?;
                }
                Ok(Value::Table(table))
            }
            InfoAtom::Map(n) => {
                let map = lua.create_table()?;
                for _ in 0..*n {
                    let key = walk(lua, atoms, bytes, inner)?;
                    let value = walk(lua, atoms, bytes, inner)?;
                    map.raw_set(key, value)?;
                }
                let table = lua.create_table()?;
                table.raw_set("map", map)?;
                Ok(Value::Table(table))
            }
            InfoAtom::Bytes(span) => Ok(Value::String(lua.create_string(&bytes[span.clone()])?)),
            InfoAtom::Integer(n) => Ok(Value::Integer(*n)),
            InfoAtom::Nil => Ok(super::nested_null(inner)),
        }
    }
    let mut atoms = page.atoms.iter();
    let result = walk(lua, &mut atoms, &page.bytes, inner)?;
    if atoms.next().is_some() {
        return Err(super::invalid("invalid stream info projection"));
    }
    Ok(result)
}

fn read_decimal_pair(
    lua: &Lua,
    values: &[String; 2],
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, text) in values.iter().enumerate() {
        let value = if inner == RespVersion::Resp3 {
            let n = text
                .parse::<f64>()
                .map_err(|_| super::invalid("invalid decimal reply"))?;
            super::nested_double(lua, n)?
        } else {
            Value::String(lua.create_string(text.as_bytes())?)
        };
        table.raw_set(i + 1, value)?;
    }
    Ok(Value::Table(table))
}
fn read_lcs(
    lua: &Lua,
    result: &nazo_state::native::LcsResult,
    with_length: bool,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let matches = lua.create_table()?;
    for (i, row) in result.matches.iter().enumerate() {
        let pair = lua.create_table()?;
        for (j, (first, last)) in [row.first, row.second].into_iter().enumerate() {
            let range = lua.create_table()?;
            range.raw_set(1, first as i64)?;
            range.raw_set(2, last as i64)?;
            pair.raw_set(j + 1, range)?;
        }
        if with_length {
            pair.raw_set(3, (row.first.1 - row.first.0 + 1) as i64)?;
        }
        matches.raw_set(i + 1, pair)?;
    }
    let table = lua.create_table()?;
    if inner == RespVersion::Resp3 {
        table.raw_set("matches", matches)?;
        table.raw_set("len", result.length as i64)?;
        let tagged = lua.create_table()?;
        tagged.raw_set("map", table)?;
        Ok(Value::Table(tagged))
    } else {
        table.raw_set(1, lua.create_string(b"matches")?)?;
        table.raw_set(2, matches)?;
        table.raw_set(3, lua.create_string(b"len")?)?;
        table.raw_set(4, result.length as i64)?;
        Ok(Value::Table(table))
    }
}

fn read_scan(
    lua: &Lua,
    page: &crate::commands::iterate::ScanPage,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let result = lua.create_table()?;
    result.raw_set(1, lua.create_string(page.cursor.as_bytes())?)?;
    result.raw_set(2, read_array(lua, page.items().map(Some), inner, None)?)?;
    Ok(Value::Table(result))
}

fn read_hash_pairs<'a>(
    lua: &Lua,
    pairs: impl Iterator<Item = (&'a [u8], &'a [u8])>,
) -> omnilua::Result<Value> {
    let result = lua.create_table()?;
    for (i, (key, value)) in pairs.enumerate() {
        let pair = lua.create_table()?;
        pair.raw_set(1, lua.create_string(key)?)?;
        pair.raw_set(2, lua.create_string(value)?)?;
        result.raw_set(i + 1, pair)?;
    }
    Ok(Value::Table(result))
}

#[cfg(feature = "search")]
fn read_suggestions<'a>(
    lua: &Lua,
    rows: impl Iterator<Item = (&'a [u8], f64, Option<&'a [u8]>)>,
    scores: bool,
    payloads: bool,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    let mut i = 1;
    for (text, score, payload) in rows {
        table.raw_set(i, lua.create_string(text)?)?;
        i += 1;
        if scores {
            let value = if inner == RespVersion::Resp3 {
                super::nested_double(lua, score)?
            } else {
                Value::String(
                    lua.create_string(nazo_state::native::format_float(score).as_bytes())?,
                )
            };
            table.raw_set(i, value)?;
            i += 1;
        }
        if payloads {
            table.raw_set(i, read_item(lua, payload, inner)?)?;
            i += 1;
        }
    }
    Ok(Value::Table(table))
}

#[cfg(feature = "search")]
fn read_aggregate_value(
    lua: &Lua,
    value: &nazo_state::native::search::expression::Value<'_>,
    inner: RespVersion,
    expand: bool,
) -> omnilua::Result<Value> {
    use nazo_state::native::search::expression::Value as Atom;
    match value {
        Atom::Dual(v) if v.render_first => read_aggregate_value(lua, &v.value, inner, expand),
        Atom::Dual(v) => read_item(lua, Some(&v.rendered), inner),
        Atom::Null | Atom::Missing => Ok(super::nested_null(inner)),
        Atom::Bytes(value) => read_item(lua, Some(value), inner),
        Atom::Number(n) if expand && inner == RespVersion::Resp3 => super::nested_double(lua, *n),
        Atom::Number(n) if expand => read_item(
            lua,
            Some(nazo_state::native::format_float(*n).as_bytes()),
            inner,
        ),
        Atom::Number(_) => read_item(lua, value.output_ref().as_deref(), inner),
        Atom::Array(values) => {
            let table = lua.create_table()?;
            for (i, value) in values.iter().enumerate() {
                table.raw_set(i + 1, read_aggregate_value(lua, value, inner, expand)?)?;
            }
            Ok(Value::Table(table))
        }
        Atom::Map(values) => {
            let table = lua.create_table()?;
            for (i, (key, value)) in values.iter().enumerate() {
                if inner == RespVersion::Resp3 {
                    table.raw_set(
                        lua.create_string(key)?,
                        read_aggregate_value(lua, value, inner, expand)?,
                    )?;
                } else {
                    table.raw_set(i * 2 + 1, lua.create_string(key)?)?;
                    table.raw_set(i * 2 + 2, read_aggregate_value(lua, value, inner, expand)?)?;
                }
            }
            if inner == RespVersion::Resp3 {
                let wrapped = lua.create_table()?;
                wrapped.raw_set("map", table)?;
                Ok(Value::Table(wrapped))
            } else {
                Ok(Value::Table(table))
            }
        }
    }
}

#[cfg(feature = "search")]
fn read_aggregate(
    lua: &Lua,
    page: &crate::search::aggregate::AggregatePage,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let result = lua.create_table()?;
    let modern = inner == RespVersion::Resp3;
    if !modern {
        result.raw_set(1, page.total as i64)?;
    }
    for (i, row) in page.rows.iter().enumerate() {
        let fields = lua.create_table()?;
        for (j, (key, value)) in row.iter().enumerate() {
            if modern {
                fields.raw_set(
                    lua.create_string(key)?,
                    read_aggregate_value(lua, value, inner, false)?,
                )?;
            } else {
                fields.raw_set(j * 2 + 1, lua.create_string(key)?)?;
                fields.raw_set(j * 2 + 2, read_aggregate_value(lua, value, inner, false)?)?;
            }
        }
        if modern {
            let attributes = lua.create_table()?;
            attributes.raw_set("map", fields)?;
            let item = lua.create_table()?;
            item.raw_set(tag(lua, "ok", b"extra_attributes")?, attributes)?;
            item.raw_set(tag(lua, "ok", b"values")?, lua.create_table()?)?;
            let row = lua.create_table()?;
            row.raw_set("map", item)?;
            result.raw_set(i + 1, row)?;
        } else {
            result.raw_set(i + 2, fields)?;
        }
    }
    let page_value = if modern {
        search_map(
            lua,
            result,
            crate::engine::SearchPageMeta {
                total: page.total as i64,
                expand: false,
                prefix_limited: page.prefix_expansions_limited,
                timed_out: false,
            },
        )?
    } else {
        Value::Table(result)
    };
    if let Some(cursor) = page.cursor {
        let wrapped = lua.create_table()?;
        wrapped.raw_set(1, page_value)?;
        wrapped.raw_set(2, cursor as i64)?;
        Ok(Value::Table(wrapped))
    } else {
        Ok(page_value)
    }
}

#[cfg(feature = "search")]
fn read_hybrid(
    lua: &Lua,
    page: &crate::search::hybrid::HybridPage,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let modern = inner == RespVersion::Resp3;
    let results = lua.create_table()?;
    for (i, row) in page.rows.iter().enumerate() {
        let fields = lua.create_table()?;
        for (j, (key, value)) in row.iter().enumerate() {
            if modern {
                fields.raw_set(
                    lua.create_string(key)?,
                    read_aggregate_value(lua, value, inner, page.expand)?,
                )?;
            } else {
                fields.raw_set(j * 2 + 1, lua.create_string(key)?)?;
                fields.raw_set(
                    j * 2 + 2,
                    read_aggregate_value(lua, value, inner, page.expand)?,
                )?;
            }
        }
        if modern {
            let row = lua.create_table()?;
            row.raw_set("map", fields)?;
            results.raw_set(i + 1, row)?;
        } else {
            results.raw_set(i + 1, fields)?;
        }
    }
    let warnings = lua.create_table()?;
    if page.limited {
        warnings.raw_set(
            1,
            tag(lua, "ok", b"Max prefix expansions limit was reached")?,
        )?;
    }
    let elapsed = if modern {
        super::nested_double(lua, page.elapsed)?
    } else {
        Value::String(lua.create_string(nazo_state::native::format_float(page.elapsed).as_bytes())?)
    };
    let table = lua.create_table()?;
    for (i, (key, value)) in [
        (
            b"total_results".as_slice(),
            Value::Integer(page.total as i64),
        ),
        (b"results", Value::Table(results)),
        (b"warnings", Value::Table(warnings)),
        (b"execution_time", elapsed),
    ]
    .into_iter()
    .enumerate()
    {
        let key = tag(lua, "ok", key)?;
        if modern {
            table.raw_set(key, value)?;
        } else {
            table.raw_set(i * 2 + 1, key)?;
            table.raw_set(i * 2 + 2, value)?;
        }
    }
    if modern {
        let wrapped = lua.create_table()?;
        wrapped.raw_set("map", table)?;
        Ok(Value::Table(wrapped))
    } else {
        Ok(Value::Table(table))
    }
}

#[cfg(feature = "search")]
fn read_legacy(
    lua: &Lua,
    page: &crate::search::legacy::LegacyPage,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let document =
        |fields: Option<&nazo_state::native::search::DocumentFields>| -> omnilua::Result<Value> {
            let Some(fields) = fields else {
                return Ok(super::nested_null(inner));
            };
            let table = lua.create_table()?;
            for (i, (key, value)) in fields
                .iter()
                .map_err(|error| invalid(&error.to_string()))?
                .enumerate()
            {
                table.raw_set(i * 2 + 1, lua.create_string(key)?)?;
                table.raw_set(i * 2 + 2, lua.create_string(value)?)?;
            }
            Ok(Value::Table(table))
        };
    if !page.multi {
        return document(page.documents.first().and_then(Option::as_ref));
    }
    let table = lua.create_table()?;
    for (i, fields) in page.documents.iter().enumerate() {
        table.raw_set(i + 1, document(fields.as_ref())?)?;
    }
    Ok(Value::Table(table))
}

#[cfg(feature = "search")]
fn read_spell<'a, I, J>(
    lua: &Lua,
    rows: I,
    full: bool,
    documents: usize,
    inner: RespVersion,
) -> omnilua::Result<Value>
where
    I: Iterator<Item = (&'a [u8], J)>,
    J: Iterator<Item = (&'a [u8], usize)>,
{
    let modern = inner == RespVersion::Resp3;
    let root = lua.create_table()?;
    let results = if modern {
        lua.create_table()?
    } else {
        root.clone()
    };
    if full {
        if modern {
            root.raw_set(tag(lua, "ok", b"total_docs")?, documents as i64)?;
        } else {
            root.raw_set(1, documents as i64)?;
        }
    }
    for (idx, (term, candidates)) in rows.enumerate() {
        let suggestions = lua.create_table()?;
        for (i, (candidate, hits)) in candidates.enumerate() {
            let score = nazo_state::native::search::expression::format_number(
                hits as f64 / if full { 1. } else { documents.max(1) as f64 },
            );
            let pair = lua.create_table()?;
            if modern {
                let field = lua.create_table()?;
                let number = score.parse::<f64>().expect("formatted finite score");
                field.raw_set(
                    lua.create_string(candidate)?,
                    super::nested_double(lua, number)?,
                )?;
                pair.raw_set("map", field)?;
            } else {
                pair.raw_set(1, lua.create_string(score.as_bytes())?)?;
                pair.raw_set(2, lua.create_string(candidate)?)?;
            }
            suggestions.raw_set(i + 1, pair)?;
        }
        if modern {
            results.raw_set(lua.create_string(term)?, suggestions)?;
        } else {
            let row = lua.create_table()?;
            row.raw_set(1, tag(lua, "ok", b"TERM")?)?;
            row.raw_set(2, lua.create_string(term)?)?;
            row.raw_set(3, suggestions)?;
            root.raw_set(idx + 1 + usize::from(full), row)?;
        }
    }
    if modern {
        let wrapper = lua.create_table()?;
        wrapper.raw_set("map", results)?;
        root.raw_set(tag(lua, "ok", b"results")?, wrapper)?;
        let wrapper = lua.create_table()?;
        wrapper.raw_set("map", root)?;
        Ok(Value::Table(wrapper))
    } else {
        Ok(Value::Table(root))
    }
}

#[cfg(feature = "search")]
fn read_synonyms<'a, I, J>(lua: &Lua, terms: I, inner: RespVersion) -> omnilua::Result<Value>
where
    I: Iterator<Item = (&'a [u8], J)>,
    J: Iterator<Item = &'a [u8]>,
{
    let table = lua.create_table()?;
    let modern = inner == RespVersion::Resp3;
    for (i, (term, groups)) in terms.enumerate() {
        let value = read_array(lua, groups.map(Some), inner, None)?;
        let key = lua.create_string(term)?;
        if modern {
            table.raw_set(key, value)?;
        } else {
            table.raw_set(2 * i + 1, key)?;
            table.raw_set(2 * i + 2, value)?;
        }
    }
    if modern {
        let wrapped = lua.create_table()?;
        wrapped.raw_set("map", table)?;
        Ok(Value::Table(wrapped))
    } else {
        Ok(Value::Table(table))
    }
}

#[cfg(feature = "search")]
fn read_search_plan(lua: &Lua, text: &str, lines: bool) -> omnilua::Result<Value> {
    if !lines {
        return Ok(Value::String(lua.create_string(text.as_bytes())?));
    }
    let table = lua.create_table()?;
    for (i, line) in text.split('\n').enumerate() {
        let escaped = if line.contains('\r') {
            std::borrow::Cow::Owned(line.replace('\r', "\\r"))
        } else {
            std::borrow::Cow::Borrowed(line)
        };
        table.raw_set(i + 1, tag(lua, "ok", escaped.as_bytes())?)?;
    }
    Ok(Value::Table(table))
}

#[cfg(feature = "search")]
fn read_status_names<'a>(
    lua: &Lua,
    names: impl Iterator<Item = &'a [u8]>,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let table = lua.create_table()?;
    for (i, name) in names.enumerate() {
        let escaped = if name.iter().any(|b| matches!(b, b'\n' | b'\r')) {
            std::borrow::Cow::Owned(
                name.iter()
                    .map(|&b| if matches!(b, b'\n' | b'\r') { b' ' } else { b })
                    .collect::<Vec<_>>(),
            )
        } else {
            std::borrow::Cow::Borrowed(name)
        };
        let value = tag(lua, "ok", &escaped)?;
        if inner == RespVersion::Resp3 {
            table.raw_set(value, true)?;
        } else {
            table.raw_set(i + 1, value)?;
        }
    }
    if inner == RespVersion::Resp3 {
        let wrapper = lua.create_table()?;
        wrapper.raw_set("set", table)?;
        Ok(Value::Table(wrapper))
    } else {
        Ok(Value::Table(table))
    }
}

#[cfg(feature = "search")]
fn read_search_profile(
    lua: &Lua,
    result: Value,
    trace: &crate::search::projection::ProjectionPage,
    hybrid: bool,
    inner: RespVersion,
) -> omnilua::Result<Value> {
    let diagnostic = read_search_projection(lua, trace)?;
    if hybrid {
        let Value::Table(table) = result else {
            return Err(invalid("invalid hybrid profile result"));
        };
        if inner == RespVersion::Resp3 {
            let Value::Table(map) = table.raw_get::<_, Value>("map")? else {
                return Err(invalid("invalid hybrid profile map"));
            };
            map.raw_set(tag(lua, "ok", b"Profile")?, diagnostic)?;
        } else {
            table.raw_set(9, diagnostic)?;
        }
        return Ok(Value::Table(table));
    }
    let entries = lua.create_table()?;
    if inner == RespVersion::Resp3 {
        entries.raw_set(tag(lua, "ok", b"Results")?, result)?;
        entries.raw_set(tag(lua, "ok", b"Profile")?, diagnostic)?;
        let wrapper = lua.create_table()?;
        wrapper.raw_set("map", entries)?;
        Ok(Value::Table(wrapper))
    } else {
        entries.raw_set(1, result)?;
        entries.raw_set(2, diagnostic)?;
        Ok(Value::Table(entries))
    }
}
#[cfg(feature = "search")]
fn read_search_projection(
    lua: &Lua,
    page: &crate::search::projection::ProjectionPage,
) -> omnilua::Result<Value> {
    use crate::search::projection::ProjectionToken;
    fn item(
        lua: &Lua,
        page: &crate::search::projection::ProjectionPage,
        at: &mut usize,
    ) -> omnilua::Result<Value> {
        let token = page
            .tokens
            .get(*at)
            .ok_or_else(|| invalid("incomplete search info projection"))?;
        *at += 1;
        Ok(match token {
            ProjectionToken::Integer(n) => Value::Integer(*n),
            ProjectionToken::Null(version) => read_item(lua, None, *version)?,
            ProjectionToken::Text(b'+', range) => tag(lua, "ok", &page.bytes[range.clone()])?,
            ProjectionToken::Text(b'$', range) => {
                Value::String(lua.create_string(&page.bytes[range.clone()])?)
            }
            ProjectionToken::Text(b',', range) => {
                let number = std::str::from_utf8(&page.bytes[range.clone()])
                    .ok()
                    .and_then(|s| s.parse::<f64>().ok())
                    .ok_or_else(|| invalid("invalid search info number"))?;
                super::nested_double(lua, number)?
            }
            ProjectionToken::Aggregate(b'*', n) => {
                let table = lua.create_table()?;
                for i in 1..=*n {
                    table.raw_set(i, item(lua, page, at)?)?;
                }
                Value::Table(table)
            }
            ProjectionToken::Aggregate(b'%', n) => {
                let table = lua.create_table()?;
                for _ in 0..*n {
                    let key = item(lua, page, at)?;
                    let value = item(lua, page, at)?;
                    table.raw_set(key, value)?;
                }
                let result = lua.create_table()?;
                result.raw_set("map", table)?;
                Value::Table(result)
            }
            _ => return Err(invalid("invalid search info projection")),
        })
    }
    let mut at = 0;
    let result = item(lua, page, &mut at)?;
    if at != page.tokens.len() {
        return Err(invalid("trailing search info projection"));
    }
    Ok(result)
}
