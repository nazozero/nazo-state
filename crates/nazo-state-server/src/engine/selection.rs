//! Shared protocol projection for list/sorted-set selections.
use crate::{resp, resp_codec::RespVersion};

#[derive(Clone, Copy)]
pub(crate) enum SelectionRows<'a> {
    Items(&'a [Vec<u8>]),
    Scores {
        values: &'a [(Vec<u8>, f64)],
        flat: bool,
    },
}

pub(crate) fn write_selection(
    out: &mut Vec<u8>,
    key: Option<&[u8]>,
    rows: SelectionRows<'_>,
    version: RespVersion,
) {
    let array = |out: &mut Vec<u8>, len: usize| resp::array(out, len);
    match rows {
        SelectionRows::Items(values) => {
            if let Some(key) = key {
                array(out, 2);
                resp::bulk(out, Some(key));
            }
            array(out, values.len());
            for value in values {
                resp::bulk(out, Some(value));
            }
        }
        SelectionRows::Scores { values, flat } => write_scores(
            out,
            key,
            values
                .iter()
                .map(|(member, score)| (member.as_slice(), *score)),
            flat,
            version,
        ),
    }
}

// Check the true reply's aggregate size and node count before a staged edit
// publishes. No serialization or copying is needed to decide admission.
pub(crate) fn selection_bound(
    key: Option<&[u8]>,
    rows: SelectionRows<'_>,
    version: RespVersion,
    limits: crate::commands::ReplyLimits,
) -> Option<usize> {
    let array = |n: usize| resp::decimal_digits(n) + 3;
    let bulk = |value: &[u8]| {
        (value.len() <= limits.value_bytes)
            .then(|| value.len() + resp::decimal_digits(value.len()) + 5)
    };
    let mut size = 0usize;
    let mut nodes = 1usize;
    match rows {
        SelectionRows::Items(values) => {
            size += array(values.len());
            nodes += values.len();
            if let Some(key) = key {
                nodes += 2;
                size += array(2) + bulk(key)?;
            }
            for value in values {
                size = size.checked_add(bulk(value)?)?;
            }
        }
        SelectionRows::Scores { values, flat } => {
            return score_bound(
                key,
                values
                    .iter()
                    .map(|(member, score)| (member.as_slice(), *score)),
                flat,
                version,
                limits,
            );
        }
    }
    (nodes <= limits.nodes && size <= limits.frame_bytes).then_some(size)
}

#[cfg(feature = "lua")]
pub(crate) enum OwnedSelection {
    Items(Vec<Vec<u8>>),
    Scores {
        values: Vec<(Vec<u8>, f64)>,
        flat: bool,
    },
}

#[cfg(feature = "lua")]
impl OwnedSelection {
    pub(crate) fn view(&self) -> SelectionRows<'_> {
        match self {
            Self::Items(values) => SelectionRows::Items(values),
            Self::Scores { values, flat } => SelectionRows::Scores {
                values,
                flat: *flat,
            },
        }
    }
}

#[cfg(feature = "lua")]
pub struct SelectionPage<'a> {
    pub(crate) key: Option<&'a [u8]>,
    pub(crate) rows: OwnedSelection,
}

#[cfg(feature = "lua")]
impl SelectionPage<'_> {
    pub(crate) fn take_rows(&mut self) -> OwnedSelection {
        std::mem::replace(&mut self.rows, OwnedSelection::Items(Vec::new()))
    }
}

/// A read-only projected score sequence, borrowed while the original row is locked.
/// Only cross-thread Function handoff owns the bytes.
#[cfg(feature = "lua")]
pub struct BorrowedScores<'a> {
    pub(crate) rows: &'a [(&'a [u8], f64)],
    pub(crate) flat: bool,
}
#[cfg(feature = "lua")]
impl BorrowedScores<'_> {
    pub(crate) fn wire_bound(
        &self,
        version: RespVersion,
        limits: crate::commands::ReplyLimits,
    ) -> Option<usize> {
        score_bound(None, self.rows.iter().copied(), self.flat, version, limits)
    }

    pub(crate) fn append(&self, out: &mut Vec<u8>, version: RespVersion) {
        write_scores(out, None, self.rows.iter().copied(), self.flat, version);
    }
}

pub(crate) fn write_scores<'a>(
    out: &mut Vec<u8>,
    key: Option<&[u8]>,
    values: impl ExactSizeIterator<Item = (&'a [u8], f64)>,
    flat: bool,
    version: RespVersion,
) {
    if flat {
        resp::array(out, values.len() * 2 + usize::from(key.is_some()));
        if let Some(key) = key {
            resp::bulk(out, Some(key));
        }
    } else {
        if let Some(key) = key {
            resp::array(out, 2);
            resp::bulk(out, Some(key));
        }
        resp::array(out, values.len());
    }
    for (member, score) in values {
        if !flat {
            resp::array(out, 2);
        }
        resp::bulk(out, Some(member));
        let text = nazo_state::native::format_float(score);
        if version == RespVersion::Resp3 {
            out.push(b',');
            out.extend_from_slice(text.as_bytes());
            out.extend_from_slice(b"\r\n");
        } else {
            resp::bulk(out, Some(text.as_bytes()));
        }
    }
}

fn score_bound<'a>(
    key: Option<&[u8]>,
    values: impl ExactSizeIterator<Item = (&'a [u8], f64)>,
    flat: bool,
    version: RespVersion,
    limits: crate::commands::ReplyLimits,
) -> Option<usize> {
    let array = |n: usize| resp::decimal_digits(n) + 3;
    let bulk = |value: &[u8]| {
        (value.len() <= limits.value_bytes)
            .then(|| value.len() + resp::decimal_digits(value.len()) + 5)
    };
    let mut nodes = 1 + values.len().checked_mul(if flat { 2 } else { 3 })?;
    let mut size = array(if flat {
        values.len() * 2 + usize::from(key.is_some())
    } else {
        values.len()
    });
    if let Some(key) = key {
        nodes += if flat { 1 } else { 2 };
        size += bulk(key)? + if flat { 0 } else { array(2) };
    }
    if nodes > limits.nodes {
        return None;
    }
    for (member, score) in values {
        let text = nazo_state::native::format_float(score);
        size = size.checked_add(bulk(member)? + if flat { 0 } else { array(2) })?;
        size = size.checked_add(if version == RespVersion::Resp3 {
            text.as_bytes().len() + 3
        } else {
            bulk(text.as_bytes())?
        })?;
    }
    (size <= limits.frame_bytes).then_some(size)
}

/// Sparse indexed results shared by range scans and predicates. Values stay
/// borrowed until an actual cross-thread Function result is required.
#[cfg(feature = "lua")]
pub struct IndexedValues<'a> {
    pub(crate) rows: &'a [(u64, &'a [u8])],
    pub(crate) with_values: bool,
}
#[cfg(feature = "lua")]
impl IndexedValues<'_> {
    pub(crate) fn wire_bound(&self, limits: crate::commands::ReplyLimits) -> Option<usize> {
        let nodes = 1 + self
            .rows
            .len()
            .checked_mul(if self.with_values { 3 } else { 1 })?;
        if nodes > limits.nodes {
            return None;
        }
        let mut size = resp::decimal_digits(self.rows.len()) + 3;
        for (_, value) in self.rows {
            size = size.checked_add(30)?;
            if self.with_values {
                if value.len() > limits.value_bytes {
                    return None;
                }
                size = size.checked_add(value.len() + resp::decimal_digits(value.len()) + 9)?;
            }
        }
        (size <= limits.frame_bytes).then_some(size)
    }
}
pub(crate) fn write_indexed(
    out: &mut Vec<u8>,
    rows: &[(u64, &[u8])],
    with_values: bool,
    version: RespVersion,
) {
    resp::array(out, rows.len());
    for &(index, value) in rows {
        if with_values {
            resp::array(out, 2);
        }
        crate::commands::wire_unsigned(out, index, version);
        if with_values {
            resp::bulk(out, Some(value));
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum NumberValue {
    Unsigned(u64),
    Double(f64),
}

pub(crate) fn write_numeric_fields(
    out: &mut Vec<u8>,
    fields: &[(&'static [u8], NumberValue)],
    version: RespVersion,
) {
    let map = version == RespVersion::Resp3;
    resp::aggregate_header(
        out,
        if map { b'%' } else { b'*' },
        fields.len() * if map { 1 } else { 2 },
    );
    for &(name, value) in fields {
        resp::bulk(out, Some(name));
        match value {
            NumberValue::Unsigned(n) => crate::commands::wire_unsigned(out, n, version),
            NumberValue::Double(n) => crate::commands::float(out, n, version),
        }
    }
}

/// Borrowed geospatial result. The Function VM copies only member bytes into
/// its packed response, while the synchronous Lua VM consumes these rows.
#[derive(Clone, Copy)]
pub struct GeoHit<M> {
    pub(crate) member: M,
    pub(crate) score: f64,
    pub(crate) point: nazo_state::native::GeoPoint,
    pub(crate) distance: f64,
}
#[derive(Clone, Copy, Default)]
pub struct GeoOptions {
    pub(crate) withdist: bool,
    pub(crate) withhash: bool,
    pub(crate) withcoord: bool,
}
impl GeoOptions {
    pub(crate) fn extra(self) -> usize {
        usize::from(self.withdist) + usize::from(self.withhash) + usize::from(self.withcoord)
    }
}
#[cfg(feature = "lua")]
pub struct GeoHits<'a> {
    pub(crate) rows: &'a [GeoHit<&'a [u8]>],
    pub(crate) scale: f64,
    pub(crate) options: GeoOptions,
}
#[cfg(feature = "lua")]
impl GeoHits<'_> {
    pub(crate) fn wire_bound(&self, limits: crate::commands::ReplyLimits) -> Option<usize> {
        let o = self.options;
        let nodes = 1usize.checked_add(self.rows.len().checked_mul(
            1 + usize::from(o.extra() > 0) + o.extra() + 2 * usize::from(o.withcoord),
        )?)?;
        if nodes > limits.nodes {
            return None;
        }
        let size = self.rows.iter().try_fold(8usize, |size, row| {
            if row.member.len() > limits.value_bytes {
                return None;
            }
            size.checked_add(row.member.len())?
                .checked_add(16 + 40 * o.extra() + 40 * usize::from(o.withcoord))
        })?;
        (size <= limits.frame_bytes).then_some(size)
    }
}

pub(crate) fn write_geo_hits(
    out: &mut Vec<u8>,
    rows: &[GeoHit<&[u8]>],
    scale: f64,
    o: GeoOptions,
    version: RespVersion,
) {
    resp::array(out, rows.len());
    for hit in rows {
        if o.extra() != 0 {
            resp::array(out, 1 + o.extra());
        }
        resp::bulk(out, Some(hit.member));
        if o.withdist {
            resp::bulk(out, Some(format!("{:.4}", hit.distance / scale).as_bytes()));
        }
        if o.withhash {
            resp::int(out, hit.score as i64);
        }
        if o.withcoord {
            resp::array(out, 2);
            crate::commands::float(out, hit.point.longitude, version);
            crate::commands::float(out, hit.point.latitude, version);
        }
    }
}
