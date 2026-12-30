use super::{
    Adapter, Args, Engine, Native, RespVersion, bulk, count, float, int, integer, invalid, io,
    resp, score,
};
use nazo_state::native::GeoPoint;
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
    GeoPoint::meters_per_unit(raw)
        .ok_or_else(|| invalid("ERR unsupported unit provided. please use M, KM, FT, MI"))
}
fn position(out: &mut Vec<u8>, p: GeoPoint, ver: RespVersion) {
    count(out, b'*', 2);
    float(out, p.longitude, ver);
    float(out, p.latitude, ver);
}
pub(super) fn run(
    engine: &impl Engine,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    if !super::metadata::accepts_arity(name, a.len()) {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = a.at(1);
    match name {
        b"GEOADD" => {
            let (i, opt, ch) = super::sorted::add_options(name, a)?;
            if i == n || !(n - i).is_multiple_of(3) {
                return Err(invalid("ERR syntax error"));
            }
            let entries = (i..n)
                .step_by(3)
                .map(|i| Ok((point(a.at(i), a.at(i + 1))?, a.at(i + 2))))
                .collect::<io::Result<Vec<_>>>()?;
            let (added, changed) = db.geoadd(key, &entries, opt)?;
            int(out, if ch { changed } else { added } as i64);
            engine.list_pushed(key);
        }
        b"GEOPOS" | b"GEOHASH" => {
            // Hold the read guard for lookups only. Coordinate conversion and
            // RESP formatting do not need to pin the source.
            let mut scores = smallvec::SmallVec::<[Option<f64>; 8]>::with_capacity(n - 2);
            db.with_sorted_set(key, |iter| {
                for member in a.tail(2) {
                    scores.push(iter.score(member)?);
                }
                Ok(())
            })?;
            count(out, b'*', n - 2);
            for score in scores {
                if let Some(s) = score {
                    let p = GeoPoint::decode(s);
                    if name == b"GEOPOS" {
                        position(out, p, ver)
                    } else {
                        bulk(out, Some(&p.geohash()));
                    }
                } else {
                    out.extend_from_slice(if name == b"GEOPOS" {
                        resp::nil_array(ver)
                    } else {
                        resp::nil(ver)
                    })
                }
            }
        }
        b"GEODIST" if n <= 5 => {
            let scale = a.get(4).map(unit).transpose()?.unwrap_or(1.);
            let points = db.with_sorted_set(key, |iter| {
                Ok(iter.score(a.at(2))?.zip(iter.score(a.at(3))?))
            })?;
            if let Some((left, right)) = points {
                let distance = GeoPoint::decode(left).distance(GeoPoint::decode(right)) / scale;
                bulk(out, Some(format!("{distance:.4}").as_bytes()));
            } else {
                out.extend_from_slice(resp::nil(ver))
            }
        }
        b"GEODIST" => resp::wrong_arity(out, name),
        _ => return search::run(engine, name, a, out, ver),
    }
    Ok(true)
}
