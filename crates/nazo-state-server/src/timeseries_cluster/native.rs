//! Versioned, shard-local time-series reads without a local Lua runtime.
//!
//! The transport envelope inherits the original TS command's ACL metadata.
//! The coordinator reads the named caller's grants and this result in the
//! same MULTI/EXEC. No caller name in the envelope can confer permissions.
use super::{QueryBudget, Request, Row, array, bytes, error};
use crate::{
    engine::Engine,
    resp::{self, Args},
    resp_codec::Frame,
};
use nazo_state::native::timeseries::Sample;
use std::{
    io,
    time::{Duration, Instant},
};

mod packed;

pub(crate) const LOCAL: &[u8] = b"TS._LOCAL";
const UNSUPPORTED: &[u8] = b"NAZOTS_UNSUPPORTED unsupported shard protocol version";
const INVALID: &str = "ERR Invalid native time-series shard request";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum WireFormat {
    V1,
    V2,
}
impl WireFormat {
    fn from_version(version: &[u8]) -> Option<Self> {
        match version {
            b"1" => Some(Self::V1),
            b"2" => Some(Self::V2),
            _ => None,
        }
    }
    fn version(self) -> &'static [u8] {
        match self {
            Self::V1 => b"1",
            Self::V2 => b"2",
        }
    }
    fn marker(self) -> &'static [u8] {
        match self {
            Self::V1 => b"nazo-ts:1",
            Self::V2 => b"nazo-ts:2",
        }
    }
}

/// Only the five read-only multi-key operations can be wrapped. In particular,
/// envelopes cannot recursively wrap themselves or transport a write command.
pub(crate) fn operation_args(args: Args<'_>) -> Option<(u64, Args<'_>)> {
    if !args.get(0)?.eq_ignore_ascii_case(LOCAL) {
        return None;
    }
    if WireFormat::from_version(args.get(1)?).is_none()
        || args.len() < 4
        || !super::query(args.at(3))
    {
        return None;
    }
    let milliseconds = std::str::from_utf8(args.at(2)).ok()?.parse().ok()?;
    Some((milliseconds, args.skip(3)))
}

pub(crate) fn deadline(milliseconds: u64) -> Instant {
    let now = Instant::now();
    now.checked_add(Duration::from_millis(milliseconds.min(5_000)))
        .unwrap_or(now)
}

/// An EXEC child retains the deadline captured when it was queued. Entering
/// the handler can shorten an enclosing request deadline, never extend it.
pub(crate) struct Deadline(Option<Instant>);
impl Deadline {
    pub(crate) fn enter(deadline: Instant) -> Self {
        let previous = super::DEADLINE.get();
        super::DEADLINE.set(Some(previous.map_or(deadline, |old| old.min(deadline))));
        Self(previous)
    }
}
impl Drop for Deadline {
    fn drop(&mut self) {
        super::DEADLINE.set(self.0);
    }
}

pub(crate) fn execute(engine: &impl Engine, args: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    let start = out.len();
    let result = (|| {
        if args
            .get(1)
            .is_some_and(|version| WireFormat::from_version(version).is_none())
        {
            return Err(error(std::str::from_utf8(UNSUPPORTED).unwrap()));
        }
        let (milliseconds, operation) = operation_args(args).ok_or_else(|| error(INVALID))?;
        let format = WireFormat::from_version(args.at(1)).unwrap();
        if engine.script_mode() {
            return Err(super::denied_context());
        }
        let _deadline = Deadline::enter(deadline(milliseconds));
        super::check_deadline()?;
        if let Some(coordinator) = engine.time_series_cluster() {
            coordinator.check_available()?;
        }
        // The shared query entry rechecks command and key grants, including
        // AUTH or ACL changes that preceded this envelope in EXEC.
        crate::commands::timeseries::local_query(engine, operation, out, format)
    })();
    match result {
        Err(error) if super::is_reply(&error) => {
            out.truncate(start);
            resp::error(out, &format!("-{error}"));
            Ok(())
        }
        result => result,
    }
}

pub(super) fn request_args<'a>(
    query: &'a Request<'_>,
    milliseconds: &'a [u8],
    format: WireFormat,
) -> Vec<&'a [u8]> {
    let mut args = Vec::with_capacity(query.operation.len() + 3);
    args.extend([LOCAL, format.version(), milliseconds]);
    args.extend(query.operation.tail(0));
    args
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Unsupported {
    CommandMissing,
    VersionUnsupported,
}
impl std::fmt::Display for Unsupported {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::CommandMissing => "Native time-series shard command is unavailable",
            Self::VersionUnsupported => "Native time-series shard protocol version is unavailable",
        })
    }
}
impl std::error::Error for Unsupported {}
pub(super) fn unsupported(reason: Unsupported) -> io::Error {
    io::Error::new(io::ErrorKind::Unsupported, reason)
}
pub(super) fn unsupported_reason(error: &io::Error) -> Option<Unsupported> {
    error.get_ref()?.downcast_ref::<Unsupported>().copied()
}
pub(super) fn unsupported_reply(message: &[u8]) -> bool {
    message == UNSUPPORTED
}
pub(super) fn unsupported_command(args: &[&[u8]], message: &[u8]) -> Option<Unsupported> {
    if !args
        .first()
        .is_some_and(|name| name.eq_ignore_ascii_case(LOCAL))
    {
        return None;
    }
    // Old Nazo rejects an unknown queued command with this exact message.
    // Redis includes the unknown command's name. Never classify an execution,
    // authentication, permission, timeout or malformed-reply error this way.
    if unsupported_reply(message) {
        Some(Unsupported::VersionUnsupported)
    } else if message == b"ERR command not supported in MULTI"
        || message.starts_with(b"ERR unknown command 'TS._LOCAL'")
        || message.starts_with(b"ERR unknown command `TS._LOCAL`")
    {
        Some(Unsupported::CommandMissing)
    } else {
        None
    }
}

fn room(out: &[u8], extra: usize) -> io::Result<()> {
    if out
        .len()
        .checked_add(extra)
        .is_none_or(|size| size > resp::MAX_FRAME)
    {
        Err(error("ERR reply exceeds service limit"))
    } else {
        Ok(())
    }
}
fn count(out: &mut Vec<u8>, marker: u8, count: usize) -> io::Result<()> {
    let count = i64::try_from(count).map_err(|_| error("ERR reply exceeds service limit"))?;
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], marker, count));
    Ok(())
}
pub(crate) fn begin(out: &mut Vec<u8>, rows: usize, format: WireFormat) -> io::Result<()> {
    room(out, 64)?;
    count(out, b'*', 2)?;
    resp::bulk(out, Some(format.marker()));
    count(out, b'*', rows)?;
    Ok(())
}
fn emit_samples(out: &mut Vec<u8>, samples: &[Sample], format: WireFormat) -> io::Result<()> {
    let length = samples
        .len()
        .checked_mul(16)
        .ok_or_else(|| error("ERR reply exceeds service limit"))?;
    if length > resp::MAX_BULK {
        return Err(error("ERR reply exceeds service limit"));
    }
    room(out, length.saturating_add(32))?;
    if format == WireFormat::V2 && packed::emit_if_smaller(out, samples)? {
        return Ok(());
    }
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'$', length as i64));
    for (i, &(timestamp, value)) in samples.iter().enumerate() {
        if i.is_multiple_of(1024) {
            super::check_deadline()?;
        }
        out.extend_from_slice(&timestamp.to_le_bytes());
        out.extend_from_slice(&value.to_bits().to_le_bytes());
    }
    out.extend_from_slice(b"\r\n");
    Ok(())
}
pub(crate) fn row(
    out: &mut Vec<u8>,
    key: &[u8],
    labels: &[(Vec<u8>, Vec<u8>)],
    samples: &[Sample],
    columns: Option<&[Vec<Sample>]>,
    format: WireFormat,
) -> io::Result<()> {
    super::check_deadline()?;
    room(out, key.len().saturating_add(64))?;
    count(out, b'*', 4)?;
    resp::bulk(out, Some(key));
    count(out, b'*', labels.len())?;
    for (name, value) in labels {
        room(
            out,
            name.len().saturating_add(value.len()).saturating_add(64),
        )?;
        count(out, b'*', 2)?;
        resp::bulk(out, Some(name));
        resp::bulk(out, Some(value));
    }
    emit_samples(out, samples, format)?;
    let columns = columns.unwrap_or_default();
    room(out, 32)?;
    count(out, b'*', columns.len())?;
    for column in columns {
        emit_samples(out, column, format)?;
    }
    Ok(())
}

fn samples(
    frame: Frame<'_>,
    budget: &mut QueryBudget,
    format: WireFormat,
) -> io::Result<Vec<Sample>> {
    if format == WireFormat::V2 && matches!(&frame, Frame::Array(_)) {
        return packed::parse(frame, budget);
    }
    let data = bytes(frame)?;
    if !data.len().is_multiple_of(16) {
        return Err(error("ERR Invalid native shard sample block"));
    }
    budget.charge(data.len())?;
    let mut samples = Vec::with_capacity(data.len() / 16);
    for (i, raw) in data.as_chunks::<16>().0.iter().enumerate() {
        if i.is_multiple_of(1024) {
            super::check_deadline()?;
        }
        samples.push((
            u64::from_le_bytes(raw[..8].try_into().unwrap()),
            f64::from_bits(u64::from_le_bytes(raw[8..].try_into().unwrap())),
        ));
    }
    Ok(samples)
}
pub(super) fn parse(
    frame: Frame<'_>,
    query: &Request<'_>,
    format: WireFormat,
) -> io::Result<Vec<Row>> {
    let mut envelope = array(frame)?.into_iter();
    if bytes(
        envelope
            .next()
            .ok_or_else(|| error("ERR Missing native shard version"))?,
    )? != format.marker()
    {
        return Err(error("ERR Invalid native shard version"));
    }
    let rows = array(
        envelope
            .next()
            .ok_or_else(|| error("ERR Missing native shard rows"))?,
    )?;
    if envelope.next().is_some() {
        return Err(error("ERR Invalid native shard envelope"));
    }
    let mut budget = QueryBudget::default();
    let mut result = Vec::new();
    for (i, row) in rows.into_iter().enumerate() {
        if i.is_multiple_of(1024) {
            super::check_deadline()?;
        }
        budget.charge(2 * std::mem::size_of::<Row>())?;
        let mut fields = array(row)?.into_iter();
        let key = bytes(
            fields
                .next()
                .ok_or_else(|| error("ERR Missing native shard key"))?,
        )?;
        budget.charge(key.len())?;
        let key = key.to_vec();
        let mut labels = Vec::new();
        for label in array(
            fields
                .next()
                .ok_or_else(|| error("ERR Missing native shard labels"))?,
        )? {
            let mut pair = array(label)?.into_iter();
            let name = bytes(
                pair.next()
                    .ok_or_else(|| error("ERR Missing native shard label"))?,
            )?;
            let value = bytes(
                pair.next()
                    .ok_or_else(|| error("ERR Missing native shard label value"))?,
            )?;
            if pair.next().is_some() {
                return Err(error("ERR Invalid native shard label"));
            }
            budget.charge(
                name.len()
                    .saturating_add(value.len())
                    .saturating_add(2 * std::mem::size_of::<(Vec<u8>, Vec<u8>)>()),
            )?;
            labels.push((name.to_vec(), value.to_vec()));
        }
        let samples = samples(
            fields
                .next()
                .ok_or_else(|| error("ERR Missing native shard samples"))?,
            &mut budget,
            format,
        )?;
        let raw_columns = array(
            fields
                .next()
                .ok_or_else(|| error("ERR Missing native shard columns"))?,
        )?;
        if fields.next().is_some()
            || !query.multi && !raw_columns.is_empty()
            || query.multi && raw_columns.len() != query.column_count
            || query.multi && !samples.is_empty()
            || query.mode == 0 && !samples.is_empty()
            || query.mode == 1 && samples.len() > 1
        {
            return Err(error("ERR Invalid native shard row"));
        }
        let columns = if query.multi {
            budget.charge(
                raw_columns
                    .len()
                    .saturating_mul(std::mem::size_of::<Vec<Sample>>()),
            )?;
            let mut columns = Vec::with_capacity(raw_columns.len());
            for column in raw_columns {
                columns.push(self::samples(column, &mut budget, format)?);
            }
            Some(columns)
        } else {
            None
        };
        result.push(Row {
            key,
            labels,
            samples,
            columns,
            encoded: None,
            source: None,
        });
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
