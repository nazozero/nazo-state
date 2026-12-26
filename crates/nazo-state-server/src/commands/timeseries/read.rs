use super::{
    Args, Engine, RespVersion, Sample, Selection, TimeSeries, bound, count, emit_rows, eq, int,
    invalid, io, numeric, resp,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(crate) struct Read {
    pub(crate) cursor: u64,
    pub(crate) min: usize,
    pub(crate) max: Option<usize>,
    pub(crate) block: Option<u64>,
}
impl Read {
    pub(crate) fn parse(engine: &impl Engine, a: Args<'_>) -> io::Result<Self> {
        let wrong = || {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR wrong number of arguments for 'ts.read' command",
            )
        };
        if a.len() < 3 {
            return Err(wrong());
        }
        let mut read = Self {
            cursor: 0,
            min: 1,
            max: None,
            block: None,
        };
        let mut i = 3;
        while i < a.len() {
            if eq(a.at(i), b"BLOCK") && read.block.is_none() {
                let parse = |n| a.get(n).and_then(|n| super::super::integer::<u64>(n).ok());
                read.block = Some(parse(i + 1).ok_or_else(|| {
                    invalid("TSDB: BLOCK milliseconds must be a non-negative integer")
                })?);
                read.min = usize::try_from(parse(i + 2).ok_or_else(wrong)?).unwrap_or(usize::MAX);
                if read.min == 0 {
                    return Err(invalid("TSDB: BLOCK min_count must be a positive integer"));
                }
                i += 3;
            } else if eq(a.at(i), b"MAX_COUNT") && read.max.is_none() {
                let n = a
                    .get(i + 1)
                    .and_then(|v| super::super::integer::<usize>(v).ok())
                    .filter(|n| *n != 0)
                    .ok_or_else(|| invalid("TSDB: MAX_COUNT must be a positive integer"))?;
                read.max = Some(n);
                i += 2;
            } else {
                return Err(wrong());
            }
        }
        if read.max.is_some_and(|n| n < read.min) {
            return Err(invalid("TSDB: BLOCK min_count must be <= MAX_COUNT"));
        }
        read.cursor = match a.at(2) {
            b"-" => 0,
            b"+" | b"$" => engine.get(a.at(1), |value| -> io::Result<u64> {
                let Some(value) = value else { return Ok(0) };
                let view = TimeSeries::open(value).map_err(|_| {
                    invalid("WRONGTYPE Operation against a key holding the wrong kind of value")
                })?;
                Ok(view
                    .last
                    .map_or(0, |s| s.0.saturating_add(u64::from(a.at(2) == b"$"))))
            })??,
            raw => super::super::integer(raw).map_err(|_| invalid("TSDB: invalid timestamp"))?,
        };
        Ok(read)
    }
    pub(crate) fn render(
        self,
        engine: &impl Engine,
        key: &[u8],
        flush: bool,
        out: &mut Vec<u8>,
        v: RespVersion,
    ) -> io::Result<bool> {
        engine.get(key, |value| -> io::Result<bool> {
            let mut rows = Vec::new();
            if let Some(value) = value {
                let view = TimeSeries::open(value).map_err(|_| {
                    invalid("WRONGTYPE Operation against a key holding the wrong kind of value")
                })?;
                let floor = self.cursor.max(view.cutoff());
                for row in view.samples() {
                    let row = row?;
                    if row.0 < floor {
                        continue;
                    }
                    rows.push(row);
                    if rows.len() >= self.max.unwrap_or(usize::MAX) {
                        break;
                    }
                }
            }
            if !flush && rows.len() < self.min {
                return Ok(false);
            }
            emit_rows(out, &rows, v)?;
            Ok(true)
        })?
    }
}

pub(super) fn nrange(
    engine: &impl Engine,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    reverse: bool,
) -> io::Result<()> {
    let n = super::super::integer::<usize>(a.at(1))
        .ok()
        .filter(|n| *n > 0)
        .ok_or_else(|| invalid("ERR TSDB: numkeys must be a positive integer"))?;
    if n > a.len() - 4 {
        resp::wrong_arity(out, a.at(0));
        return Ok(());
    }
    let lo = bound(a.at(n + 2))?;
    let hi = bound(a.at(n + 3))?;
    let options: Vec<_> = a.tail(n + 4).collect();
    let agg = options.iter().position(|p| eq(p, b"AGGREGATION"));
    let mut selections = Vec::new();
    for i in 0..n {
        let mut opts = Vec::new();
        if let Some(at) = agg {
            if options.len() < at + n + 2
                || super::super::integer::<i64>(options[at + 1 + i]).is_ok()
            {
                return Err(invalid(
                    "ERR TSDB: the number of AGGREGATION arguments must be equal to numkeys",
                ));
            }
            opts.extend_from_slice(&options[..=at]);
            opts.push(options[at + 1 + i]);
            opts.extend_from_slice(&options[at + n + 1..]);
        } else {
            opts.extend_from_slice(&options);
        }
        let selection = Selection::parse_options(&opts, lo, hi)?;
        selections.push(selection);
    }
    let mut extra = Vec::<Vec<u8>>::new();
    loop {
        let keys: Vec<_> = a
            .tail(2)
            .take(n)
            .chain(extra.iter().map(Vec::as_slice))
            .collect();
        let more = engine.read_many_dyn(&keys, |values| -> io::Result<Vec<Vec<u8>>> {
            let mut views = values[..n]
                .iter()
                .map(|v| {
                    TimeSeries::open(v.ok_or_else(|| invalid("ERR TSDB: the key does not exist"))?)
                })
                .collect::<io::Result<Vec<_>>>()?;
            let mut more = Vec::new();
            for (index, (view, selection)) in views.iter_mut().zip(&selections).enumerate() {
                if selection.latest
                    && let Some(source) = view.meta.source
                {
                    if let Some(pos) = keys.iter().position(|k| *k == source) {
                        view.meta.latest =
                            values[pos]
                                .map(TimeSeries::open)
                                .transpose()?
                                .and_then(|s| {
                                    s.meta
                                        .rules
                                        .iter()
                                        .find(|r| r.dest == keys[index])
                                        .and_then(|r| r.latest())
                                });
                    } else {
                        more.push(source.to_vec());
                    }
                }
            }
            if !more.is_empty() {
                return Ok(more);
            }
            let mut columns = Vec::new();
            for (view, selection) in views.iter().zip(&selections) {
                let mut selection = selection.clone();
                selection.count = None;
                columns.extend(selection.columns(view, lo, hi)?);
            }
            let rows = aligned(&columns);
            emit_aligned(out, &rows, reverse, selections[0].count, true, v)?;
            Ok(more)
        })??;
        if more.is_empty() {
            return Ok(());
        }
        extra.extend(more);
    }
}
pub(super) fn aligned(columns: &[Vec<Sample>]) -> BTreeMap<u64, Vec<f64>> {
    let mut rows = BTreeMap::new();
    for (i, col) in columns.iter().enumerate() {
        for &(t, value) in col {
            rows.entry(t)
                .or_insert_with(|| vec![f64::NAN; columns.len()])[i] = value;
        }
    }
    rows
}
pub(super) fn emit_aligned(
    out: &mut Vec<u8>,
    rows: &BTreeMap<u64, Vec<f64>>,
    rev: bool,
    limit: Option<usize>,
    nested: bool,
    v: RespVersion,
) -> io::Result<()> {
    let limit = limit.unwrap_or(usize::MAX).min(rows.len());
    count(out, b'*', limit);
    let iter: Box<dyn Iterator<Item = (&u64, &Vec<f64>)>> = if rev {
        Box::new(rows.iter().rev())
    } else {
        Box::new(rows.iter())
    };
    for (&t, values) in iter.take(limit) {
        count(out, b'*', if nested { 2 } else { 1 + values.len() });
        int(out, t as i64);
        if nested {
            count(out, b'*', values.len());
        }
        for value in values {
            numeric(out, *value, v);
        }
        if out.len() > resp::MAX_FRAME {
            return Err(invalid("ERR reply exceeds service limit"));
        }
    }
    Ok(())
}
