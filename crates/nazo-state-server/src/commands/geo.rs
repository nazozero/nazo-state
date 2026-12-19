use super::{
    Adapter, Args, Change, Engine, Native, RespVersion, bulk, count, float, int, integer, invalid,
    io, resp, score,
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
    if search::run(engine, name, a, out, ver)? {
        return Ok(true);
    }
    let db = Native::new(Adapter(engine));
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
            int(out, if ch { changed } else { added } as i64);
        }
        b"GEOPOS" | b"GEOHASH" if n >= 2 => {
            let rows = db.zrange_withscores(key, 0, -1)?;
            count(out, b'*', n - 2);
            for member in a.tail(2) {
                if let Some((_, s)) = rows.iter().find(|(m, _)| m == member) {
                    let p = GeoPoint::decode(*s);
                    if name == b"GEOPOS" {
                        position(out, p, ver)
                    } else {
                        bulk(out, Some(&p.geohash()));
                    }
                } else {
                    out.extend_from_slice(if name == b"GEOPOS" && ver == RespVersion::Resp2 {
                        b"*-1\r\n"
                    } else {
                        resp::nil(ver)
                    })
                }
            }
        }
        b"GEODIST" if n == 4 || n == 5 => {
            let scale = a.get(4).map(unit).transpose()?.unwrap_or(1.);
            let points = db.zrange_withscores(key, 0, -1)?;
            let left = points.iter().find(|(m, _)| m == a.at(2));
            let right = points.iter().find(|(m, _)| m == a.at(3));
            if let Some(((_, left), (_, right))) = left.zip(right) {
                let distance = GeoPoint::decode(*left).distance(GeoPoint::decode(*right)) / scale;
                bulk(out, Some(format!("{distance:.4}").as_bytes()));
            } else {
                out.extend_from_slice(resp::nil(ver))
            }
        }
        b"GEOADD" | b"GEOPOS" | b"GEOHASH" | b"GEODIST" => resp::wrong_arity(out, name),
        _ => return Ok(false),
    }
    Ok(true)
}
