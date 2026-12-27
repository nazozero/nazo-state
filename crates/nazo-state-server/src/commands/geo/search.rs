use super::{
    Args, Change, Engine, GeoPoint, RespVersion, bulk, count, int, integer, invalid, io, point,
    position, resp, score, unit,
};
use nazo_state::native::{encode_sorted_set, sorted_set_rows};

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
    if let Some(target) = destination(name, a) {
        let mut keys = vec![source, target];
        keys.sort_unstable();
        keys.dedup();
        let source_index = keys.binary_search(&source).unwrap();
        let target_index = keys.binary_search(&target).unwrap();
        let size = engine.indexed_commit(&keys, |entries| {
            let result = select(entries[source_index].map(|entry| entry.value), name, a)?;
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
        int(out, size as i64);
    } else {
        engine.get(source, |value| -> io::Result<()> {
            let result = select(value, name, a)?;
            count(out, b'*', result.hits.len());
            for hit in result.hits {
                if result.withdist || result.withhash || result.withcoord {
                    count(
                        out,
                        b'*',
                        1 + usize::from(result.withdist)
                            + usize::from(result.withhash)
                            + usize::from(result.withcoord),
                    );
                }
                bulk(out, Some(hit.member));
                if result.withdist {
                    bulk(
                        out,
                        Some(format!("{:.4}", hit.distance / result.scale).as_bytes()),
                    );
                }
                if result.withhash {
                    int(out, hit.score as i64);
                }
                if result.withcoord {
                    position(out, hit.point, ver);
                }
            }
            Ok(())
        })??;
    }
    Ok(true)
}

struct Hit<'a> {
    member: &'a [u8],
    score: f64,
    point: GeoPoint,
    distance: f64,
}
struct Selected<'a> {
    hits: Vec<Hit<'a>>,
    scale: f64,
    storedist: bool,
    withdist: bool,
    withhash: bool,
    withcoord: bool,
}
fn radius(raw: &[u8], units: &[u8]) -> io::Result<(f64, Option<f64>, f64)> {
    let radius = score(raw).map_err(|_| invalid("ERR need numeric radius"))?;
    if radius < 0. {
        return Err(invalid("ERR radius cannot be negative"));
    }
    let scale = unit(units)?;
    Ok((radius * scale, None, scale))
}
fn member(rows: &[(&[u8], f64)], name: &[u8]) -> io::Result<GeoPoint> {
    rows.iter()
        .find(|(m, _)| *m == name)
        .map(|(_, s)| GeoPoint::decode(*s))
        .ok_or_else(|| invalid("ERR could not decode requested zset member"))
}
fn select<'a>(value: Option<&'a [u8]>, name: &[u8], a: Args<'_>) -> io::Result<Selected<'a>> {
    // Type precedence and all membership reads refer to this same snapshot.
    let points = sorted_set_rows(value)?;
    let search = name == b"GEOSEARCH" || name == b"GEOSEARCHSTORE";
    let store = destination(name, a).is_some();
    let mut result = Selected {
        hits: Vec::new(),
        scale: 1.,
        storedist: false,
        withdist: false,
        withhash: false,
        withcoord: false,
    };
    let (mut center, mut shape) = (None, None);
    let (mut frommember, mut fromloc, mut byradius, mut bybox) = (false, false, false, false);
    let (mut sort, mut limit, mut any) = (None, None, false);
    let mut i = if search {
        if store { 3 } else { 2 }
    } else if name.starts_with(b"GEORADIUSBYMEMBER") {
        if value.is_some() {
            center = Some(member(&points, a.at(2))?);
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
            result.withdist = true;
        } else if token.eq_ignore_ascii_case(b"WITHHASH") {
            result.withhash = true;
        } else if token.eq_ignore_ascii_case(b"WITHCOORD") {
            result.withcoord = true;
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
            limit = Some(crate::commands::count_limit(count));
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
                center = Some(member(&points, a.at(i))?);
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
    if store && (result.withdist || result.withhash || result.withcoord) {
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
        let start = points.partition_point(|(_, score)| *score < lower);
        let end = points.partition_point(|(_, score)| *score < upper);
        for &(member, score) in &points[start..end] {
            let point = GeoPoint::decode(score);
            let distance = center.distance(point);
            if height.map_or(distance <= width, |h| center.within_box(point, width, h)) {
                result.hits.push(Hit {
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
