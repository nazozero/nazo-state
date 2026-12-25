use super::{
    Adapter, Args, Change, Engine, Native, NativeExecution, RespVersion, bulk, count, float,
    integer, invalid, io, resp, score,
};
use nazo_state::native::{GeoPoint, ZAddOptions};
mod search;
pub(crate) use search::destination;
fn point(lon: &[u8], lat: &[u8]) -> io::Result<GeoPoint> {
    let x = score(lon)?;
    let y = score(lat)?;
    GeoPoint::new(x, y).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("ERR invalid longitude,latitude pair {x:.6},{y:.6}"),
        )
    })
}
fn unit(raw: &[u8]) -> io::Result<f64> {
    match raw.to_ascii_lowercase().as_slice() {
        b"m" => Ok(1.),
        b"km" => Ok(1000.),
        b"mi" => Ok(1609.34),
        b"ft" => Ok(0.3048),
        _ => Err(invalid(
            "ERR unsupported unit provided. please use M, KM, FT, MI",
        )),
    }
}
pub(super) fn position(out: &mut Vec<u8>, p: GeoPoint, ver: RespVersion) {
    count(out, b'*', 2);
    float(out, p.longitude, ver);
    float(out, p.latitude, ver);
}
fn points<'a, const BOUNDED: bool>(
    iter: nazo_state::native::SortedSetIter<'_>,
    members: impl Iterator<Item = &'a [u8]>,
    mut work: usize,
) -> io::Result<smallvec::SmallVec<[Option<GeoPoint>; 8]>> {
    members
        .map(|member| {
            Ok(iter
                .score_with_budget::<BOUNDED>(member, &mut work)?
                .map(GeoPoint::decode))
        })
        .collect()
}

pub(super) fn run(
    engine: &impl Engine,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    if search::run(engine, name, a, out, ver, exec)? {
        return Ok(true);
    }
    let db = Native::new(Adapter::new(engine));
    let n = a.len();
    let key = a.get(1).unwrap_or(b"");
    match name {
        b"GEOADD" if n >= 5 => {
            let mut i = 2;
            let mut opt = ZAddOptions::default();
            let mut ch = false;
            while i < n {
                if a.at(i).eq_ignore_ascii_case(b"NX") {
                    opt.nx = true
                } else if a.at(i).eq_ignore_ascii_case(b"XX") {
                    opt.xx = true
                } else if a.at(i).eq_ignore_ascii_case(b"CH") {
                    ch = true
                } else {
                    break;
                }
                i += 1;
            }
            if opt.nx && opt.xx {
                return Err(invalid(
                    "ERR XX and NX options at the same time are not compatible",
                ));
            }
            if i == n || !(n - i).is_multiple_of(3) {
                return Err(invalid("ERR syntax error"));
            }
            let entries = (i..n)
                .step_by(3)
                .map(|i| Ok((point(a.at(i), a.at(i + 1))?, a.at(i + 2))))
                .collect::<io::Result<Vec<_>>>()?;
            let (added, changed) = db.geoadd(key, &entries, opt)?;
            super::scalar_integer(&mut exec.sink, out, if ch { changed } else { added } as i64);
        }
        b"GEOPOS" | b"GEOHASH" if n >= 2 => {
            let work_limit = exec.budget.collection_work();
            let reply = exec.budget.reply_limits();
            if reply.is_some_and(|limits| n - 1 > limits.nodes) {
                return Err(invalid("ERR command reply exceeds budget"));
            }
            let read = |iter: nazo_state::native::SortedSetIter<'_>| -> io::Result<()> {
                let points = if let Some(work) = work_limit {
                    points::<true>(iter, a.tail(2), work)?
                } else {
                    points::<false>(iter, a.tail(2), 0)?
                };
                if name == b"GEOPOS" {
                    if reply.is_some_and(|limits| {
                        1 + points.len() + 2 * points.iter().flatten().count() > limits.nodes
                    }) {
                        return Err(invalid("ERR command reply exceeds budget"));
                    }
                    #[cfg(feature = "lua")]
                    if let Some(emit) = exec.sink.as_deref_mut() {
                        emit(out, crate::engine::ReadReply::Coordinates(&points));
                        return Ok(());
                    }
                    super::wire_coordinates(out, &points, ver);
                } else if exec.sink.is_some() {
                    let hashes: smallvec::SmallVec<[Option<[u8; 11]>; 8]> =
                        points.iter().map(|p| p.map(GeoPoint::geohash)).collect();
                    let values: smallvec::SmallVec<[Option<&[u8]>; 8]> = hashes
                        .iter()
                        .map(|p| p.as_ref().map(<[u8; 11]>::as_slice))
                        .collect();
                    super::projected_array(exec, out, &values, ver)?;
                } else {
                    count(out, b'*', points.len());
                    for p in points {
                        if let Some(p) = p {
                            bulk(out, Some(&p.geohash()));
                        } else {
                            out.extend_from_slice(resp::nil(ver));
                        }
                    }
                }
                Ok(())
            };
            if work_limit.is_some() {
                Native::new(Adapter::projected(engine)).with_sorted_set(key, read)?;
            } else {
                db.with_sorted_set(key, read)?;
            }
        }
        b"GEODIST" if n == 4 || n == 5 => {
            let scale = a.get(4).map(unit).transpose()?.unwrap_or(1.);
            let work_limit = exec.budget.collection_work();
            let read = |iter: nazo_state::native::SortedSetIter<'_>| -> io::Result<()> {
                let (left, right) = if let Some(mut work) = work_limit {
                    (
                        iter.score_with_budget::<true>(a.at(2), &mut work)?,
                        iter.score_with_budget::<true>(a.at(3), &mut work)?,
                    )
                } else {
                    (iter.score(a.at(2))?, iter.score(a.at(3))?)
                };
                if let Some((left, right)) = left.zip(right) {
                    let distance = GeoPoint::decode(left).distance(GeoPoint::decode(right)) / scale;
                    super::scalar_item(
                        &mut exec.sink,
                        out,
                        Some(format!("{distance:.4}").as_bytes()),
                        ver,
                    );
                } else {
                    super::scalar_item(&mut exec.sink, out, None, ver);
                }
                Ok(())
            };
            if work_limit.is_some() {
                Native::new(Adapter::projected(engine)).with_sorted_set(key, read)?;
            } else {
                db.with_sorted_set(key, read)?;
            }
        }
        b"GEOADD" | b"GEOPOS" | b"GEOHASH" | b"GEODIST" => resp::wrong_arity(out, name),
        _ => return Ok(false),
    }
    Ok(true)
}
