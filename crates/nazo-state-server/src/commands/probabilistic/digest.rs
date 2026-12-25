use super::{
    Adapter, Args, Engine, Native, RespVersion, Sketch, emit_decimal, emit_decimals, emit_info,
    integer, invalid, io, is, resp,
};
use nazo_state::native::probabilistic::Digest;

fn absent() -> io::Error {
    invalid("ERR T-Digest: key does not exist")
}
fn parse(raw: &[u8], error: &'static str) -> io::Result<f64> {
    super::super::score(raw).map_err(|_| invalid(error))
}
fn compression(raw: &[u8]) -> io::Result<u64> {
    let n = integer::<i64>(raw)
        .map_err(|_| invalid("ERR T-Digest: error parsing compression parameter"))?;
    u64::try_from(n).ok().filter(|n| *n != 0).ok_or_else(|| {
        invalid("ERR T-Digest: compression parameter needs to be a positive integer")
    })
}
pub(super) fn execute<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    execution: &mut crate::commands::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    match verb {
        b"TDIGEST.CREATE" | b"TDIGEST.ADD" | b"TDIGEST.RESET" => {
            mutate(engine, verb, a, out, execution)
        }
        b"TDIGEST.MERGE" => merge(engine, a, out, execution),
        _ => query(engine, verb, a, out, v, execution),
    }
}
fn mutate<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    execution: &mut crate::commands::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    let budget = execution.budget;
    let sink = &mut execution.sink;
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = a.at(1);
    match verb {
        b"TDIGEST.CREATE" if n == 2 || n == 4 => {
            let compression = if n == 4 {
                if !is(a.at(2), b"COMPRESSION") {
                    return Err(invalid("ERR T-Digest: wrong keyword"));
                }
                compression(a.at(3))?
            } else {
                100
            };
            db.sketch_read(key, b'T', |s| {
                if s.is_some() {
                    Err(invalid("ERR T-Digest: key already exists"))
                } else {
                    Ok(())
                }
            })?;
            db.sketch_create(key, Sketch::Digest(Digest::new(compression)?))?;
            crate::commands::scalar_ok(sink, out);
        }
        b"TDIGEST.ADD" if n >= 3 => {
            let outcome = db.sketch_update(
                key,
                b'T',
                || Err(absent()),
                |s| {
                    let Sketch::Digest(d) = s else { unreachable!() };
                    let values = a
                        .tail(2)
                        .map(|raw| {
                            let value = parse(raw, "ERR T-Digest: error parsing val parameter")?;
                            if !value.is_finite() {
                                return Err(invalid(
                                    "ERR T-Digest: val parameter needs to be a finite number",
                                ));
                            }
                            Ok(value)
                        })
                        .collect::<io::Result<Vec<_>>>()?;
                    // Commit accepted observations before reporting a later add error.
                    if let Some((mut work, bytes)) =
                        budget.collection_work().zip(budget.max_value_bytes())
                    {
                        Ok(values
                            .into_iter()
                            .try_for_each(|value| d.add_bounded(value, 1, &mut work, bytes)))
                    } else {
                        Ok(values.into_iter().try_for_each(|value| d.add(value, 1)))
                    }
                },
            )?;
            outcome?;
            crate::commands::scalar_ok(sink, out);
        }
        b"TDIGEST.RESET" if n == 2 => {
            db.sketch_update(
                key,
                b'T',
                || Err(absent()),
                |s| {
                    let Sketch::Digest(d) = s else { unreachable!() };
                    d.reset();
                    Ok(())
                },
            )?;
            crate::commands::scalar_ok(sink, out);
        }
        _ => resp::wrong_arity(out, a.at(0)),
    }
    Ok(true)
}
fn rank_of(d: &Digest<'_>, value: f64, reverse: bool) -> i64 {
    if d.size() == 0 {
        -2
    } else if value < d.min {
        if reverse { d.size() as i64 } else { -1 }
    } else if value > d.max {
        if reverse { -1 } else { d.size() as i64 }
    } else {
        let position = d.cdf(value) * d.size() as f64;
        if reverse {
            (d.size() as f64 - position.round()).round() as i64
        } else {
            (position.floor() + f64::from(position.fract() > 0.5)) as i64
        }
    }
}

fn value_at_rank(d: &Digest<'_>, rank: u64, reverse: bool) -> f64 {
    if d.size() == 0 {
        f64::NAN
    } else if rank == 0 {
        if reverse { d.max } else { d.min }
    } else if rank >= d.size() {
        if reverse {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        }
    } else {
        d.quantile(if reverse {
            (d.size() - rank - 1) as f64 / d.size() as f64
        } else {
            rank as f64 / d.size() as f64
        })
    }
}
fn digest_query<P, R>(
    db: &Native<impl nazo_state::native::NativeBackend>,
    key: &[u8],
    prepare: impl FnOnce() -> io::Result<P>,
    read: impl FnOnce(&Digest<'_>, P) -> io::Result<R>,
    limits: Option<(usize, usize)>,
    queries: usize,
) -> io::Result<R> {
    if let Some((work, bytes)) = limits {
        db.digest_query_bounded(key, prepare, read, queries, work, bytes)
    } else {
        db.digest_query(key, prepare, read)
    }
}
fn query<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    execution: &mut crate::commands::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    let budget = execution.budget;
    let sink = &mut execution.sink;
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = a.at(1);
    let limits = budget.collection_work().zip(budget.max_value_bytes());
    if budget
        .reply_items()
        .is_some_and(|limit| n.saturating_sub(2) > limit)
    {
        return Err(invalid("ERR command reply exceeds budget"));
    }
    match verb {
        b"TDIGEST.MIN" | b"TDIGEST.MAX" if n == 2 => {
            db.sketch_read_mode(key, b'T', limits.is_some(), |s| {
                let Some(Sketch::Digest(d)) = s else {
                    return Err(absent());
                };
                let value = if d.size() == 0 {
                    f64::NAN
                } else if verb == b"TDIGEST.MIN" {
                    d.min
                } else {
                    d.max
                };
                emit_decimal(sink, out, value, v);
                Ok(())
            })?
        }
        b"TDIGEST.INFO" if n == 2 => db.sketch_read_mode(key, b'T', limits.is_some(), |s| {
            let Some(Sketch::Digest(d)) = s else {
                return Err(absent());
            };
            let fields = [
                ("Compression", d.compression),
                ("Capacity", d.capacity()),
                ("Merged nodes", u64::from(d.merged)),
                ("Unmerged nodes", d.nodes() as u64 - u64::from(d.merged)),
                ("Merged weight", d.merged_weight),
                ("Unmerged weight", d.unmerged_weight),
                ("Observations", d.size()),
                ("Total compressions", d.compressions),
                ("Memory usage", 80 + 16 * d.capacity()),
            ]
            .map(|(name, value)| (name, Some(crate::engine::NumberValue::Unsigned(value))));
            emit_info(sink, out, &fields, false, v);
            Ok(())
        })?,
        b"TDIGEST.QUANTILE" | b"TDIGEST.CDF" | b"TDIGEST.RANK" | b"TDIGEST.REVRANK" if n >= 3 => {
            let quantile = verb == b"TDIGEST.QUANTILE";
            let cdf = verb == b"TDIGEST.CDF";
            digest_query(
                &db,
                key,
                || {
                    a.tail(2)
                        .map(|raw| {
                            let value = parse(
                                raw,
                                if quantile {
                                    "ERR T-Digest: error parsing quantile"
                                } else if cdf {
                                    "ERR T-Digest: error parsing cdf"
                                } else {
                                    "ERR T-Digest: error parsing value"
                                },
                            )?;
                            if quantile && !(0. ..=1.).contains(&value) {
                                return Err(invalid("ERR T-Digest: quantile should be in [0,1]"));
                            }
                            Ok(value)
                        })
                        .collect::<io::Result<Vec<_>>>()
                },
                |d, values| {
                    if sink.is_some() {
                        if quantile || cdf {
                            let rows: smallvec::SmallVec<[f64; 8]> = values
                                .into_iter()
                                .map(|value| {
                                    if quantile {
                                        d.quantile(value)
                                    } else {
                                        d.cdf(value)
                                    }
                                })
                                .collect();
                            emit_decimals(sink, out, &rows, v);
                        } else {
                            let reverse = verb == b"TDIGEST.REVRANK";
                            let rows: smallvec::SmallVec<[i64; 8]> = values
                                .into_iter()
                                .map(|value| rank_of(d, value, reverse))
                                .collect();
                            crate::commands::numeric_slice(sink, out, &rows, v);
                        }
                    } else {
                        // Preserve the normal streaming wire path.
                        super::count(out, b'*', values.len());
                        for value in values {
                            if quantile {
                                super::decimal(out, d.quantile(value), v);
                            } else if cdf {
                                super::decimal(out, d.cdf(value), v);
                            } else {
                                super::int(out, rank_of(d, value, verb == b"TDIGEST.REVRANK"));
                            }
                        }
                    }
                    Ok(())
                },
                limits,
                n - 2,
            )?;
        }
        b"TDIGEST.BYRANK" | b"TDIGEST.BYREVRANK" if n >= 3 => {
            let reverse = verb == b"TDIGEST.BYREVRANK";
            digest_query(
                &db,
                key,
                || {
                    a.tail(2)
                        .map(|raw| {
                            let n = integer::<i64>(raw)
                                .map_err(|_| invalid("ERR T-Digest: error parsing rank"))?;
                            u64::try_from(n)
                                .map_err(|_| invalid("ERR T-Digest: rank needs to be non negative"))
                        })
                        .collect::<io::Result<Vec<_>>>()
                },
                |d, ranks| {
                    if sink.is_some() {
                        let rows: smallvec::SmallVec<[f64; 8]> = ranks
                            .into_iter()
                            .map(|rank| value_at_rank(d, rank, reverse))
                            .collect();
                        emit_decimals(sink, out, &rows, v);
                    } else {
                        super::count(out, b'*', ranks.len());
                        for rank in ranks {
                            super::decimal(out, value_at_rank(d, rank, reverse), v);
                        }
                    }
                    Ok(())
                },
                limits,
                n - 2,
            )?;
        }
        b"TDIGEST.TRIMMED_MEAN" if n == 4 => {
            digest_query(
                &db,
                key,
                || {
                    let low_cut = parse(a.at(2), "ERR T-Digest: error parsing low_cut_percentile")?;
                    let high_cut =
                        parse(a.at(3), "ERR T-Digest: error parsing high_cut_percentile")?;
                    if !(0.0..=1.0).contains(&low_cut) || !(0.0..=1.0).contains(&high_cut) {
                        return Err(invalid(
                            "ERR T-Digest: low_cut_percentile and high_cut_percentile should be in [0,1]",
                        ));
                    }
                    if low_cut >= high_cut {
                        return Err(invalid(
                            "ERR T-Digest: low_cut_percentile should be lower than high_cut_percentile",
                        ));
                    }
                    Ok((low_cut, high_cut))
                },
                |d, (low_cut, high_cut)| {
                    emit_decimal(sink, out, d.trimmed_mean(low_cut, high_cut), v);
                    Ok(())
                },
                limits,
                1,
            )?;
        }
        _ => resp::wrong_arity(out, a.at(0)),
    }
    Ok(true)
}
fn merge<E: Engine>(
    engine: &E,
    a: Args<'_>,
    out: &mut Vec<u8>,
    execution: &mut crate::commands::NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    let budget = execution.budget;
    let sink = &mut execution.sink;
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = a.at(1);
    if n < 4 {
        resp::wrong_arity(out, a.at(0));
        return Ok(true);
    }
    let num =
        integer::<i64>(a.at(2)).map_err(|_| invalid("ERR T-Digest: error parsing numkeys"))?;
    if num <= 0 {
        return Err(invalid(
            "ERR T-Digest: numkeys needs to be a positive integer",
        ));
    }
    if num as u64 > (n - 3) as u64 {
        resp::wrong_arity(out, a.at(0));
        return Ok(true);
    }
    let num = num as usize;
    let (mut requested, mut replace) = (None, false);
    let mut i = num + 3;
    while i < n {
        if is(a.at(i), b"COMPRESSION") {
            requested = Some(compression(a.get(i + 1).ok_or_else(|| {
                invalid("ERR wrong number of arguments for 'tdigest.merge' command")
            })?)?);
            i += 2;
        } else if is(a.at(i), b"OVERRIDE") {
            replace = true;
            i += 1;
        } else {
            return Err(invalid("ERR T-Digest: wrong keyword"));
        }
    }
    let sources: Vec<_> = a.tail(3).take(num).collect();
    if let Some((work, bytes)) = budget.collection_work().zip(budget.max_value_bytes()) {
        db.digest_merge_bounded(key, &sources, requested, replace, work, bytes)?;
    } else {
        db.digest_merge(key, &sources, requested, replace)?;
    }
    crate::commands::scalar_ok(sink, out);
    Ok(true)
}
