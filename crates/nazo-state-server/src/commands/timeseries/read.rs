use super::super::Aggregate;
use super::{
    Args, Engine, RespVersion, Sample, Selection, TimeSeries, bound, count, emit_rows, eq, int,
    invalid, io, numeric, resp,
};

#[derive(Clone, Copy)]
enum Cursor {
    At(u64),
    Last { exclusive: bool },
}

#[derive(Clone, Copy)]
pub(crate) struct Read {
    cursor: Cursor,
    pub(crate) min: u64,
    pub(crate) max: Option<u64>,
    pub(crate) block: Option<u64>,
}
impl Read {
    pub(crate) fn blocking(a: Args<'_>) -> bool {
        a.len() >= 3 && a.tail(3).any(|p| eq(p, b"BLOCK"))
    }

    pub(crate) fn parse(a: Args<'_>) -> io::Result<Self> {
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
            cursor: Cursor::At(0),
            min: 1,
            max: None,
            block: None,
        };
        let parse = |n| a.get(n).and_then(|n| super::super::integer::<u64>(n).ok());
        let mut i = 3;
        while i < a.len() {
            if eq(a.at(i), b"BLOCK") && read.block.is_none() {
                read.block = Some(parse(i + 1).ok_or_else(|| {
                    invalid("TSDB: BLOCK milliseconds must be a non-negative integer")
                })?);
                read.min = parse(i + 2).ok_or_else(wrong)?;
                if read.min == 0 {
                    return Err(invalid("TSDB: BLOCK min_count must be a positive integer"));
                }
                i += 3;
            } else if eq(a.at(i), b"MAX_COUNT") && read.max.is_none() {
                let n = parse(i + 1)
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
            b"-" => Cursor::At(0),
            b"+" | b"$" => Cursor::Last {
                exclusive: a.at(2) == b"$",
            },
            raw => Cursor::At(
                super::super::integer(raw).map_err(|_| invalid("TSDB: invalid timestamp"))?,
            ),
        };
        Ok(read)
    }
    pub(crate) fn render(
        &mut self,
        engine: &impl Engine,
        key: &[u8],
        flush: bool,
        out: &mut Vec<u8>,
        v: RespVersion,
    ) -> io::Result<bool> {
        engine.get(key, |value| -> io::Result<bool> {
            let mut rows = Vec::new();
            let view = value
                .map(|value| {
                    TimeSeries::open(value).map_err(|_| {
                        invalid("WRONGTYPE Operation against a key holding the wrong kind of value")
                    })
                })
                .transpose()?;
            // Resolve $ and + against the first read. Later polls must keep
            // the same lower bound, including when the key was absent.
            let cursor = match self.cursor {
                Cursor::At(t) => t,
                Cursor::Last { exclusive } => {
                    let t = view
                        .as_ref()
                        .and_then(|view| view.last)
                        .map_or(0, |s| s.0.saturating_add(u64::from(exclusive)));
                    self.cursor = Cursor::At(t);
                    t
                }
            };
            if let Some(view) = view {
                let floor = cursor.max(view.cutoff());
                for row in view.samples() {
                    let row = row?;
                    if row.0 < floor {
                        continue;
                    }
                    rows.push(row);
                    if rows.len() as u64 >= self.max.unwrap_or(u64::MAX) {
                        break;
                    }
                }
            }
            if !flush && (rows.len() as u64) < self.min {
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
    let start = n + 4;
    let mut options: Vec<_> = a.tail(start).collect();
    // NRANGE inserts one aggregation name per key before the shared duration.
    let mut names = Vec::new();
    let selection = if let Some(at) = options.iter().position(|p| eq(p, b"AGGREGATION")) {
        let wrong_count =
            || invalid("ERR TSDB: the number of AGGREGATION arguments must be equal to numkeys");
        if options.len() < at + n + 2 || super::super::integer::<i64>(options[at + 1]).is_ok() {
            return Err(wrong_count());
        }
        let additional = at + 2..at + n + 1;
        options.drain(additional.clone());
        let selection = Selection::parse_options(&options, lo, hi)?;
        for index in additional {
            let name = a.at(start + index);
            if super::super::integer::<i64>(name).is_ok() {
                return Err(wrong_count());
            }
            names.push(Selection::aggregation_names(name)?);
        }
        if options[at + 3..].iter().any(|arg| eq(arg, b"AGGREGATION")) {
            // As in RANGE, a later aggregation replaces the earlier one.
            names.clear();
        }
        selection
    } else {
        Selection::parse_options(&options, lo, hi)?
    };
    let mut extra = Vec::<Vec<u8>>::new();
    let mut observed = 0;
    loop {
        let keys: Vec<_> = a
            .tail(2)
            .take(n)
            .chain(extra.iter().map(Vec::as_slice))
            .collect();
        // A larger snapshot re-reads every explicit key. With LFU, count
        // only newly discovered sources, then fetch the whole snapshot
        // without counting existing keys again.
        let _retry = if observed != 0
            && !nazo_state::AccessNoTouch::is_active()
            && engine.access_config().mode == nazo_state::AccessMode::Lfu
        {
            engine.count_existing(&keys[observed..])?;
            Some(nazo_state::AccessNoTouch::enter())
        } else {
            None
        };
        let more = engine.read_many_dyn(&keys, |values| -> io::Result<Vec<Vec<u8>>> {
            let mut views = values[..n]
                .iter()
                .map(|v| {
                    TimeSeries::open(v.ok_or_else(|| invalid("ERR TSDB: the key does not exist"))?)
                })
                .collect::<io::Result<Vec<_>>>()?;
            let mut missing = smallvec::SmallVec::<[&[u8]; 4]>::new();
            for (index, view) in views.iter_mut().enumerate() {
                if selection.latest
                    && let Some(source) = view.meta.source
                {
                    if let Some(pos) = keys.iter().position(|k| *k == source) {
                        view.reconcile_source(keys[index], values[pos])?;
                    } else {
                        missing.push(source);
                    }
                }
            }
            if !missing.is_empty() {
                missing.sort_unstable();
                missing.dedup();
                return Ok(missing.into_iter().map(<[u8]>::to_vec).collect());
            }
            let mut columns = Vec::new();
            let mut names = names.iter();
            for (index, view) in views.iter().enumerate() {
                let name = if index == 0 {
                    None
                } else {
                    names.next().map(Vec::as_slice)
                };
                columns.extend(selection.columns(view, lo, hi, name, reverse)?);
            }
            emit_aligned(out, &mut columns, reverse, selection.count, true, v)?;
            Ok(Vec::new())
        })??;
        if more.is_empty() {
            return Ok(());
        }
        observed = keys.len();
        extra.extend(more);
    }
}
/// Merge only the requested rows. A later sample at the same time replaces
/// its predecessor, including LATEST and clamped aggregation timestamps.
pub(super) fn emit_aligned(
    out: &mut Vec<u8>,
    columns: &mut [Vec<Sample>],
    rev: bool,
    limit: Option<usize>,
    nested: bool,
    v: RespVersion,
) -> io::Result<()> {
    for column in columns.iter_mut() {
        if !column.is_sorted_by_key(|s| s.0) {
            column.sort_by_key(|s| s.0);
        }
        column.dedup_by(|later, earlier| {
            if later.0 == earlier.0 {
                earlier.1 = later.1;
                true
            } else {
                false
            }
        });
    }
    let mut remaining: Vec<_> = columns.iter().map(Vec::as_slice).collect();
    let next = |column: &[Sample]| {
        if rev {
            column.last().copied()
        } else {
            column.first().copied()
        }
    };
    let reply = Aggregate::new(out, b'*');
    let mut emitted = 0;
    while emitted < limit.unwrap_or(usize::MAX) {
        let heads = remaining.iter().filter_map(|c| next(c).map(|s| s.0));
        let Some(t) = (if rev { heads.max() } else { heads.min() }) else {
            break;
        };
        count(
            reply.out,
            b'*',
            if nested { 2 } else { 1 + remaining.len() },
        );
        int(reply.out, t as i64);
        if nested {
            count(reply.out, b'*', remaining.len());
        }
        for column in &mut remaining {
            let value = match next(column) {
                Some((time, value)) if time == t => {
                    *column = if rev {
                        &column[..column.len() - 1]
                    } else {
                        &column[1..]
                    };
                    value
                }
                _ => f64::NAN,
            };
            numeric(reply.out, value, v);
        }
        if reply.out.len() > resp::MAX_FRAME {
            return Err(invalid("ERR reply exceeds service limit"));
        }
        emitted += 1;
    }
    reply.finish(emitted)
}
