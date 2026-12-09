use super::*;
use nazo_state::native::{GeoPoint, ZAddOptions};
fn point(lon: &[u8], lat: &[u8]) -> io::Result<GeoPoint> {
    let x = score(lon)?;
    let y = score(lat)?;
    GeoPoint::new(x, y).map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("ERR invalid longitude,latitude pair {x},{y}"),
        )
    })
}
fn unit(raw: &[u8]) -> io::Result<f64> {
    match raw {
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
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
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
        b"GEOSEARCH" if n >= 7 => {
            let mut center = None;
            let mut shape = None;
            let mut i = 2;
            let mut withdist = false;
            let mut withhash = false;
            let mut withcoord = false;
            let mut sort = None;
            let mut limit = None;
            let points = db.zrange_withscores(key, 0, -1)?;
            while i < n {
                let w = a.at(i);
                i += 1;
                if w.eq_ignore_ascii_case(b"FROMMEMBER") && i < n {
                    if center.is_some() {
                        return Err(invalid(
                            "ERR FROMMEMBER and FROMLONLAT options at the same time are not compatible",
                        ));
                    }
                    let p = points
                        .iter()
                        .find(|(m, _)| m == a.at(i))
                        .ok_or_else(|| invalid("ERR could not decode requested zset member"))?;
                    center = Some(GeoPoint::decode(p.1));
                    i += 1;
                } else if w.eq_ignore_ascii_case(b"FROMLONLAT") && i + 1 < n {
                    if center.is_some() {
                        return Err(invalid(
                            "ERR FROMMEMBER and FROMLONLAT options at the same time are not compatible",
                        ));
                    }
                    center = Some(point(a.at(i), a.at(i + 1))?);
                    i += 2;
                } else if w.eq_ignore_ascii_case(b"BYRADIUS") && i + 1 < n {
                    if shape.is_some() {
                        return Err(invalid(
                            "ERR BYRADIUS and BYBOX options at the same time are not compatible",
                        ));
                    }
                    let radius = score(a.at(i))?;
                    let scale = unit(a.at(i + 1))?;
                    if radius < 0. {
                        return Err(invalid("ERR radius cannot be negative"));
                    }
                    shape = Some((radius * scale, None, scale));
                    i += 2;
                } else if w.eq_ignore_ascii_case(b"BYBOX") && i + 2 < n {
                    if shape.is_some() {
                        return Err(invalid(
                            "ERR BYRADIUS and BYBOX options at the same time are not compatible",
                        ));
                    }
                    let width = score(a.at(i))?;
                    let height = score(a.at(i + 1))?;
                    let scale = unit(a.at(i + 2))?;
                    if width < 0. || height < 0. {
                        return Err(invalid("ERR height or width cannot be negative"));
                    }
                    shape = Some((width * scale, Some(height * scale), scale));
                    i += 3;
                } else if w.eq_ignore_ascii_case(b"WITHDIST") {
                    withdist = true
                } else if w.eq_ignore_ascii_case(b"WITHHASH") {
                    withhash = true
                } else if w.eq_ignore_ascii_case(b"WITHCOORD") {
                    withcoord = true
                } else if w.eq_ignore_ascii_case(b"ASC") {
                    sort = Some(false)
                } else if w.eq_ignore_ascii_case(b"DESC") {
                    sort = Some(true)
                } else if w.eq_ignore_ascii_case(b"COUNT") && i < n {
                    let k = integer::<usize>(a.at(i))?;
                    if k == 0 {
                        return Err(invalid("ERR COUNT must be > 0"));
                    }
                    limit = Some(k);
                    i += 1;
                    if i < n && a.at(i).eq_ignore_ascii_case(b"ANY") {
                        i += 1
                    }
                } else {
                    return Err(invalid("ERR syntax error"));
                }
            }
            let center = center.ok_or_else(|| {
                invalid("ERR exactly one of FROMMEMBER or FROMLONLAT must be specified")
            })?;
            let (width, height, scale) = shape.ok_or_else(|| {
                invalid("ERR exactly one of BYRADIUS and BYBOX must be specified")
            })?;
            let mut hits = Vec::new();
            for (name, s) in points {
                let p = GeoPoint::decode(s);
                let distance = center.distance(p);
                if height.map_or(distance <= width, |h| center.within_box(p, width, h)) {
                    hits.push((name, s, p, distance))
                }
            }
            if sort.is_some() || limit.is_some() {
                hits.sort_by(|a, b| a.3.total_cmp(&b.3));
                if sort == Some(true) {
                    hits.reverse()
                }
            }
            if let Some(k) = limit {
                hits.truncate(k)
            }
            count(out, b'*', hits.len());
            for (m, s, p, d) in hits {
                if withdist || withhash || withcoord {
                    count(
                        out,
                        b'*',
                        1 + usize::from(withdist) + usize::from(withhash) + usize::from(withcoord),
                    )
                }
                bulk(out, Some(&m));
                if withdist {
                    bulk(out, Some(format!("{:.4}", d / scale).as_bytes()));
                }
                if withhash {
                    int(out, s as i64)
                }
                if withcoord {
                    position(out, p, ver)
                }
            }
        }
        b"GEOADD" | b"GEOPOS" | b"GEOHASH" | b"GEODIST" | b"GEOSEARCH" => {
            resp::wrong_arity(out, name)
        }
        _ => return Ok(false),
    }
    Ok(true)
}
