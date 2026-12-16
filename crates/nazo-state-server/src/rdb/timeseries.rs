//! TimeSeries module snapshots. Chunk capacity is part of the external image;
//! unused capacity is emitted as zeros and is not kept in the native value.
use super::{len, length, string, string_out, take};
use nazo_state::native::timeseries::context::{Context, OpenBucket, TimeWeighted};
use nazo_state::native::timeseries::{Chunk, Duplicate, Rule, SeriesMeta, TimeSeries};
use std::{borrow::Cow, io};

const ID: u64 = 0x4d20_c1f9_360f_1009;
const AGGREGATES: [&[u8]; 15] = [
    b"min",
    b"max",
    b"sum",
    b"avg",
    b"count",
    b"first",
    b"last",
    b"range",
    b"std.p",
    b"std.s",
    b"var.p",
    b"var.s",
    b"twa",
    b"countnan",
    b"countall",
];

pub(super) fn matches(id: u64) -> bool {
    id >> 10 == ID >> 10
}
fn opcode(input: &mut &[u8], expected: usize) -> Result<(), String> {
    if length(input)? == expected {
        Ok(())
    } else {
        Err("Unexpected time-series RDB opcode".into())
    }
}
fn unsigned(input: &mut &[u8]) -> Result<u64, String> {
    opcode(input, 2)?;
    Ok(length(input)? as u64)
}
fn double(input: &mut &[u8]) -> Result<f64, String> {
    opcode(input, 4)?;
    Ok(f64::from_le_bytes(take(input, 8)?.try_into().unwrap()))
}
fn blob(input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    opcode(input, 5)?;
    string(input, budget)
}
fn put_u(out: &mut Vec<u8>, value: u64) {
    len(out, 2);
    len(out, value);
}
fn put_d(out: &mut Vec<u8>, value: f64) {
    len(out, 4);
    out.extend(value.to_bits().to_le_bytes());
}
fn put_b(out: &mut Vec<u8>, value: &[u8]) {
    len(out, 5);
    string_out(out, value);
}

fn read_context(
    input: &mut &[u8],
    budget: &mut usize,
    op: &[u8],
    version: u64,
) -> Result<Context, String> {
    let mut context = Context::new(op).map_err(|e| e.to_string())?;
    match &mut context {
        Context::Single { value, .. } => {
            *value = double(input)?;
            if (3..7).contains(&version) {
                unsigned(input)?;
            }
        }
        Context::First { value, empty, .. } => {
            *value = double(input)?;
            if version >= 3 {
                *empty = unsigned(input)? != 0;
            }
        }
        Context::Average {
            value,
            count,
            overflow,
        } => {
            *value = double(input)?;
            *count = double(input)?;
            if version >= 4 {
                *overflow = unsigned(input)? != 0;
            }
        }
        Context::Extrema { min, max } => {
            *max = double(input)?;
            *min = double(input)?;
            if version < 6 {
                blob(input, budget)?;
            }
        }
        Context::Variance {
            sum,
            squares,
            count,
        } => {
            *sum = double(input)?;
            *squares = double(input)?;
            *count = unsigned(input)?;
        }
        Context::TimeWeighted(state) => {
            *state = TimeWeighted {
                area: double(input)?,
                previous_time: unsigned(input)?,
                previous_value: double(input)?,
                start: unsigned(input)?,
                end: unsigned(input)?,
                first: unsigned(input)?,
                last: unsigned(input)?,
                first_bucket: unsigned(input)? != 0,
                count: unsigned(input)?,
                reverse: unsigned(input)? != 0,
            };
        }
    }
    Ok(context)
}
fn write_context(out: &mut Vec<u8>, context: Context) {
    match context {
        Context::Single { value, .. } => put_d(out, value),
        Context::First { value, empty, .. } => {
            put_d(out, value);
            put_u(out, u64::from(empty));
        }
        Context::Average {
            value,
            count,
            overflow,
        } => {
            put_d(out, value);
            put_d(out, count);
            put_u(out, u64::from(overflow));
        }
        Context::Extrema { min, max } => {
            put_d(out, max);
            put_d(out, min);
        }
        Context::Variance {
            sum,
            squares,
            count,
        } => {
            put_d(out, sum);
            put_d(out, squares);
            put_u(out, count);
        }
        Context::TimeWeighted(s) => {
            put_d(out, s.area);
            put_u(out, s.previous_time);
            put_d(out, s.previous_value);
            for value in [
                s.start,
                s.end,
                s.first,
                s.last,
                u64::from(s.first_bucket),
                s.count,
                u64::from(s.reverse),
            ] {
                put_u(out, value);
            }
        }
    }
}

pub(super) fn save(
    raw: &[u8],
    key: &[u8],
    cross_references: bool,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let series = TimeSeries::open(raw)?;
    let meta = &series.meta;
    out.push(7);
    len(out, ID);
    put_b(out, key);
    put_u(out, meta.retention);
    put_u(out, u64::from(meta.chunk_size));
    put_u(out, u64::from(!meta.compressed));
    put_u(out, series.last.map_or(0, |s| s.0));
    put_d(out, series.last.map_or(0., |s| s.1));
    put_u(out, series.len as u64);
    let duplicate = if !meta.duplicate_explicit {
        0
    } else {
        match meta.duplicate {
            Duplicate::Block => 1,
            Duplicate::Last => 2,
            Duplicate::First => 3,
            Duplicate::Min => 4,
            Duplicate::Max => 5,
            Duplicate::Sum => 6,
        }
    };
    put_u(out, duplicate);
    let source = meta.source.filter(|_| cross_references);
    put_u(out, u64::from(source.is_some()));
    if let Some(source) = source {
        put_b(out, source);
    }
    put_u(out, meta.ignore.0);
    put_d(out, meta.ignore.1);
    put_u(out, meta.labels.len() as u64);
    for &(key, value) in &meta.labels {
        put_b(out, key);
        put_b(out, value);
    }
    let rules = if cross_references {
        meta.rules.as_slice()
    } else {
        &[]
    };
    put_u(out, rules.len() as u64);
    for rule in rules {
        put_b(out, rule.dest);
        put_u(out, rule.width);
        put_u(out, rule.align);
        let op = AGGREGATES
            .iter()
            .position(|&op| op == rule.aggregation)
            .ok_or_else(|| io::Error::other("Invalid time-series aggregation"))?;
        put_u(out, op as u64 + 1);
        put_u(out, rule.state.start.unwrap_or(u64::MAX));
        put_u(out, u64::from(rule.state.valid));
        write_context(out, rule.state.context);
    }
    put_u(out, series.chunks.len() as u64);
    for chunk in &series.chunks {
        if meta.compressed {
            for word in chunk.header {
                put_u(out, word);
            }
        } else {
            for word in [chunk.first(), chunk.count(), chunk.size()] {
                put_u(out, word);
            }
        }
        len(out, 5);
        len(out, chunk.size());
        out.extend_from_slice(chunk.data());
        let padding = usize::try_from(chunk.size())
            .map_err(io::Error::other)?
            .checked_sub(chunk.data().len())
            .ok_or_else(|| io::Error::other("Invalid time-series chunk"))?;
        out.resize(
            out.len()
                .checked_add(padding)
                .ok_or_else(|| io::Error::other("Time-series image is too large"))?,
            0,
        );
    }
    len(out, 0);
    Ok(())
}

pub(super) fn load(id: u64, input: &mut &[u8], budget: &mut usize) -> Result<Vec<u8>, String> {
    let version = id & 1023;
    if !matches(id) || version > 9 {
        return Err("Unsupported time-series RDB encoding version".into());
    }
    let _self_name = blob(input, budget)?;
    let retention = unsigned(input)?;
    let mut chunk_size = unsigned(input)?;
    if version < 2 {
        chunk_size = chunk_size
            .checked_mul(16)
            .ok_or("Time-series chunk size overflow")?;
    }
    let chunk_size = u32::try_from(chunk_size).map_err(|e| e.to_string())?;
    if chunk_size == 0 || !chunk_size.is_multiple_of(8) {
        return Err("Invalid time-series chunk size".into());
    }
    let options = if version >= 1 { unsigned(input)? } else { 1 };
    let compressed = options & 1 == 0;
    let (last_time, last_value, total) = if version >= 2 {
        (unsigned(input)?, double(input)?, unsigned(input)?)
    } else {
        (0, 0., 0)
    };
    let duplicate_id = if version >= 3 { unsigned(input)? } else { 0 };
    let duplicate = match duplicate_id {
        0 | 1 => Duplicate::Block,
        2 => Duplicate::Last,
        3 => Duplicate::First,
        4 => Duplicate::Min,
        5 => Duplicate::Max,
        6 => Duplicate::Sum,
        _ => return Err("Invalid time-series duplicate policy".into()),
    };
    let source = if version >= 2 && unsigned(input)? != 0 {
        Some(blob(input, budget)?)
    } else {
        None
    };
    let ignore = if version >= 8 {
        (unsigned(input)?, double(input)?)
    } else {
        (0, 0.)
    };
    let label_count = usize::try_from(unsigned(input)?).map_err(|e| e.to_string())?;
    if label_count > input.len() / 4 {
        return Err("Invalid time-series label count".into());
    }
    let mut labels = Vec::with_capacity(label_count);
    for _ in 0..label_count {
        labels.push((blob(input, budget)?, blob(input, budget)?));
    }
    let rule_count = usize::try_from(unsigned(input)?).map_err(|e| e.to_string())?;
    if rule_count > input.len() / 10 {
        return Err("Invalid time-series rule count".into());
    }
    let mut rules = Vec::with_capacity(rule_count);
    for _ in 0..rule_count {
        let destination = blob(input, budget)?;
        let width = unsigned(input)?;
        if width == 0 {
            return Err("Invalid time-series aggregation width".into());
        }
        let align = if version >= 6 { unsigned(input)? } else { 0 };
        let aggregate = unsigned(input)?;
        let aggregate = AGGREGATES
            .get(aggregate.wrapping_sub(1) as usize)
            .ok_or("Invalid time-series aggregation")?;
        let start = unsigned(input)?;
        let valid = if version >= 9 {
            unsigned(input)? != 0
        } else {
            true
        };
        let context = read_context(input, budget, aggregate, version)?;
        rules.push((
            destination,
            *aggregate,
            width,
            align,
            OpenBucket {
                start: (start != u64::MAX).then_some(start),
                valid,
                context,
            },
        ));
    }
    let chunk_count = usize::try_from(unsigned(input)?).map_err(|e| e.to_string())?;
    if chunk_count > input.len() / 2 {
        return Err("Invalid time-series chunk count".into());
    }
    let mut chunks = Vec::new();
    if version < 2 {
        let mut chunk = Chunk::new(u64::from(chunk_size), compressed);
        for _ in 0..chunk_count {
            let sample = (unsigned(input)?, double(input)?);
            if !chunk.append(sample).map_err(|e| e.to_string())? {
                chunks.push(chunk);
                chunk = Chunk::new(u64::from(chunk_size), compressed);
                if !chunk.append(sample).map_err(|e| e.to_string())? {
                    return Err("Invalid time-series sample".into());
                }
            }
        }
        chunks.push(chunk);
    } else {
        if chunk_count == 0 {
            return Err("Time series must contain a chunk".into());
        }
        for _ in 0..chunk_count {
            let mut header = [0u64; 10];
            if compressed {
                for word in &mut header {
                    *word = unsigned(input)?;
                }
            } else {
                header[4] = unsigned(input)?;
                header[1] = unsigned(input)?;
                header[0] = unsigned(input)?;
            }
            let mut data = blob(input, budget)?;
            if data.len() as u64 != header[0] {
                return Err("Invalid time-series chunk capacity".into());
            }
            let initialized = if compressed {
                header[2].div_ceil(64).checked_mul(8)
            } else {
                header[1].checked_mul(16)
            }
            .ok_or("Invalid time-series chunk length")?;
            if initialized > data.len() as u64 {
                return Err("Truncated time-series chunk".into());
            }
            data.truncate(initialized as usize);
            chunks.push(
                Chunk::from_parts(compressed, header, Cow::Owned(data))
                    .map_err(|e| e.to_string())?,
            );
        }
    }
    opcode(input, 0)?;
    let count: u64 = chunks.iter().map(Chunk::count).sum();
    if version >= 2 && count != total {
        return Err("Time-series sample total does not match chunks".into());
    }
    let last = if count == 0 {
        None
    } else if version >= 2 {
        Some((last_time, last_value))
    } else {
        chunks.last().and_then(Chunk::last)
    };
    let meta = SeriesMeta {
        retention,
        chunk_size,
        compressed,
        duplicate,
        duplicate_explicit: duplicate_id != 0,
        ignore,
        labels: labels
            .iter()
            .map(|(k, v)| (k.as_slice(), v.as_slice()))
            .collect(),
        rules: rules
            .iter()
            .rev()
            .map(|(dest, op, width, align, state)| Rule {
                dest,
                aggregation: op,
                width: *width,
                align: *align,
                first: 0,
                state: *state,
            })
            .collect(),
        source: source.as_deref(),
        latest: None,
    };
    TimeSeries::from_parts(meta, chunks, last)
        .and_then(|s| s.encode())
        .map_err(|e| e.to_string())
}
