use super::{
    Args, Change, Engine, GeoPoint, RespVersion, integer, invalid, io, point, resp, score, unit,
};
use crate::commands::NativeExecution;
use crate::engine::selection::{GeoHit, GeoOptions};
use nazo_state::native::{SortedSetIter, encode_sorted_set, sorted_set_stream};

pub(crate) fn destination<'a>(name: &[u8], a: Args<'a>) -> Option<&'a [u8]> {
    if name.eq_ignore_ascii_case(b"GEOSEARCHSTORE") {
        return a.get(1);
    }
    if name.eq_ignore_ascii_case(b"GEOSEARCH") || name.to_ascii_uppercase().ends_with(b"_RO") {
        return None;
    }
    let start = if name.eq_ignore_ascii_case(b"GEORADIUSBYMEMBER") {
        5
    } else {
        6
    };
    let mut destination = None;
    let mut i = start;
    while i + 1 < a.len() {
        if a.at(i).eq_ignore_ascii_case(b"STORE") || a.at(i).eq_ignore_ascii_case(b"STOREDIST") {
            destination = a.get(i + 1);
            i += 2;
        } else if a.at(i).eq_ignore_ascii_case(b"COUNT") {
            i += 2;
        } else {
            i += 1;
        }
    }
    destination
}

pub(super) fn run(
    engine: &impl Engine,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    let minimum = match name {
        b"GEOSEARCH" => 7,
        b"GEOSEARCHSTORE" => 8,
        b"GEORADIUS" | b"GEORADIUS_RO" => 6,
        b"GEORADIUSBYMEMBER" | b"GEORADIUSBYMEMBER_RO" => 5,
        _ => return Ok(false),
    };
    if a.len() < minimum {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let source = a.at(if name == b"GEOSEARCHSTORE" { 2 } else { 1 });
    let work_limit = exec.budget.collection_work();
    #[cfg(feature = "lua")]
    let reply_limits = exec.budget.reply_limits();
    if let Some(target) = destination(name, a) {
        let mut keys = vec![source, target];
        keys.sort_unstable();
        keys.dedup();
        let source_index = keys.binary_search(&source).unwrap();
        let target_index = keys.binary_search(&target).unwrap();
        let size = engine.indexed_commit(&keys, |entries| {
            let value = entries[source_index].map(|entry| entry.value);
            let result = if let Some(work) = work_limit {
                select::<true>(value, name, a, work)?
            } else {
                select::<false>(value, name, a, 0)?
            };
            let size = result.hits.len();
            let mut edits: Vec<nazo_state::TransactionEdit> =
                keys.iter().map(|_| Change::Keep.into()).collect();
            if size != 0 || entries[target_index].is_some() {
                let rows = result
                    .hits
                    .iter()
                    .map(|hit| {
                        (
                            hit.member,
                            if result.storedist {
                                hit.distance / result.scale
                            } else {
                                hit.score
                            },
                        )
                    })
                    .collect();
                edits[target_index] = encode_sorted_set(rows)?.into();
            }
            Ok((edits, size))
        })?;
        if size > 0 {
            engine.list_pushed(target);
        }
        crate::commands::scalar_integer(&mut exec.sink, out, size as i64);
    } else {
        let read = |value: Option<&[u8]>| -> io::Result<()> {
            let result = if let Some(work) = work_limit {
                select::<true>(value, name, a, work)?
            } else {
                select::<false>(value, name, a, 0)?
            };
            #[cfg(feature = "lua")]
            if let Some(emit) = exec.sink.as_deref_mut() {
                let reply = crate::engine::selection::GeoHits {
                    rows: &result.hits,
                    scale: result.scale,
                    options: result.options,
                };
                if reply_limits.is_some_and(|limits| reply.wire_bound(limits).is_none()) {
                    return Err(invalid("ERR command reply exceeds budget"));
                }
                emit(out, crate::engine::ReadReply::GeoHits(&reply));
                return Ok(());
            }
            crate::engine::selection::write_geo_hits(
                out,
                &result.hits,
                result.scale,
                result.options,
                ver,
            );
            Ok(())
        };
        if work_limit.is_some() {
            engine.get_projected(source, read)??;
        } else {
            engine.get(source, read)??;
        }
    }
    Ok(true)
}

struct Selected<'a> {
    hits: Vec<GeoHit<&'a [u8]>>,
    scale: f64,
    storedist: bool,
    options: GeoOptions,
}
fn radius(raw: &[u8], units: &[u8]) -> io::Result<(f64, Option<f64>, f64)> {
    let radius = score(raw).map_err(|_| invalid("ERR need numeric radius"))?;
    if radius < 0. {
        return Err(invalid("ERR radius cannot be negative"));
    }
    let scale = unit(units)?;
    Ok((radius * scale, None, scale))
}
fn member<const BOUNDED: bool>(
    points: SortedSetIter<'_>,
    name: &[u8],
    work: &mut usize,
) -> io::Result<GeoPoint> {
    points
        .score_with_budget::<BOUNDED>(name, work)?
        .map(GeoPoint::decode)
        .ok_or_else(|| invalid("ERR could not decode requested zset member"))
}
fn select<'a, const BOUNDED: bool>(
    value: Option<&'a [u8]>,
    name: &[u8],
    a: Args<'_>,
    mut work: usize,
) -> io::Result<Selected<'a>> {
    // Type precedence and all membership reads refer to this same snapshot.
    let points = sorted_set_stream(value)?;
    let search = name == b"GEOSEARCH" || name == b"GEOSEARCHSTORE";
    let store = destination(name, a).is_some();
    let mut result = Selected {
        hits: Vec::new(),
        scale: 1.,
        storedist: false,
        options: GeoOptions::default(),
    };
    let (mut center, mut shape) = (None, None);
    let (mut frommember, mut fromloc, mut byradius, mut bybox) = (false, false, false, false);
    let (mut sort, mut limit, mut any) = (None, None, false);
    let mut i = if search {
        if store { 3 } else { 2 }
    } else if name.starts_with(b"GEORADIUSBYMEMBER") {
        if value.is_some() {
            center = Some(member::<BOUNDED>(points, a.at(2), &mut work)?);
            shape = Some(radius(a.at(3), a.at(4))?);
        }
        5
    } else {
        center = Some(point(a.at(2), a.at(3))?);
        shape = Some(radius(a.at(4), a.at(5))?);
        6
    };
    while i < a.len() {
        let token = a.at(i);
        i += 1;
        if token.eq_ignore_ascii_case(b"WITHDIST") {
            result.options.withdist = true;
        } else if token.eq_ignore_ascii_case(b"WITHHASH") {
            result.options.withhash = true;
        } else if token.eq_ignore_ascii_case(b"WITHCOORD") {
            result.options.withcoord = true;
        } else if token.eq_ignore_ascii_case(b"ANY") {
            any = true;
        } else if token.eq_ignore_ascii_case(b"ASC") {
            sort = Some(false);
        } else if token.eq_ignore_ascii_case(b"DESC") {
            sort = Some(true);
        } else if token.eq_ignore_ascii_case(b"COUNT") && i < a.len() {
            let count = integer::<i64>(a.at(i))?;
            if count <= 0 {
                return Err(invalid("ERR COUNT must be > 0"));
            }
            limit = Some(count as usize);
            i += 1;
        } else if (token.eq_ignore_ascii_case(b"STORE") || token.eq_ignore_ascii_case(b"STOREDIST"))
            && !search
            && !name.ends_with(b"_RO")
            && i < a.len()
        {
            result.storedist = token.eq_ignore_ascii_case(b"STOREDIST");
            i += 1;
        } else if token.eq_ignore_ascii_case(b"STOREDIST") && name == b"GEOSEARCHSTORE" {
            result.storedist = true;
        } else if token.eq_ignore_ascii_case(b"FROMMEMBER") && search && !fromloc && i < a.len() {
            if value.is_some() {
                center = Some(member::<BOUNDED>(points, a.at(i), &mut work)?);
            }
            frommember = true;
            i += 1;
        } else if token.eq_ignore_ascii_case(b"FROMLONLAT")
            && search
            && !frommember
            && i + 1 < a.len()
        {
            center = Some(point(a.at(i), a.at(i + 1))?);
            fromloc = true;
            i += 2;
        } else if token.eq_ignore_ascii_case(b"BYRADIUS") && search && !bybox && i + 1 < a.len() {
            shape = Some(radius(a.at(i), a.at(i + 1))?);
            byradius = true;
            i += 2;
        } else if token.eq_ignore_ascii_case(b"BYBOX") && search && !byradius && i + 2 < a.len() {
            let width = score(a.at(i)).map_err(|_| invalid("ERR need numeric width"))?;
            let height = score(a.at(i + 1)).map_err(|_| invalid("ERR need numeric height"))?;
            if width < 0. || height < 0. {
                return Err(invalid("ERR height or width cannot be negative"));
            }
            let scale = unit(a.at(i + 2))?;
            shape = Some((width * scale, Some(height * scale), scale));
            bybox = true;
            i += 3;
        } else {
            return Err(invalid("ERR syntax error"));
        }
    }
    if store && (result.options.withdist || result.options.withhash || result.options.withcoord) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "ERR {} is not compatible with WITHDIST, WITHHASH and WITHCOORD options",
                if name == b"GEOSEARCHSTORE" {
                    "GEOSEARCHSTORE"
                } else {
                    "STORE option in GEORADIUS"
                }
            ),
        ));
    }
    for (seen, choices) in [
        (frommember || fromloc, "FROMMEMBER or FROMLONLAT"),
        (byradius || bybox, "BYRADIUS and BYBOX"),
    ] {
        if search && !seen {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "ERR exactly one of {choices} can be specified for {}",
                    String::from_utf8_lossy(a.at(0))
                ),
            ));
        }
    }
    if any && limit.is_none() {
        return Err(invalid("ERR the ANY argument requires COUNT argument"));
    }
    if value.is_none() {
        return Ok(result);
    }
    let center = center.unwrap();
    let (width, height, scale) = shape.unwrap();
    result.scale = scale;
    'cells: for (lower, upper) in center.query_ranges(width, height).into_iter().flatten() {
        let mut window = points.score_window::<BOUNDED>(lower, upper, &mut work)?;
        while let Some((member, score)) = window.next_entry()? {
            if BOUNDED {
                work = work
                    .checked_sub(1)
                    .ok_or_else(|| invalid("ERR collection work exceeds budget"))?;
            }
            let point = GeoPoint::decode(score);
            let distance = center.distance(point);
            if height.map_or(distance <= width, |h| center.within_box(point, width, h)) {
                result.hits.push(GeoHit {
                    member,
                    score,
                    point,
                    distance,
                });
                if any && Some(result.hits.len()) == limit {
                    break 'cells;
                }
            }
        }
    }
    if sort.is_some() || limit.is_some() && !any {
        result.hits.sort_by(|a, b| {
            if sort == Some(true) {
                b.distance.total_cmp(&a.distance)
            } else {
                a.distance.total_cmp(&b.distance)
            }
        });
    }
    if let Some(limit) = limit {
        result.hits.truncate(limit);
    }
    Ok(result)
}
