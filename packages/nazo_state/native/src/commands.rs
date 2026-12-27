//! Binary arguments stay borrowed until a native operation needs ownership.
use super::Reply;
use nazo_state::native::{
    DocumentPath, GeoPoint, JsonSetMode, Native, NativeBackend, StreamDeletePolicy,
    StreamThreshold, StreamTrim, WriteIntent, encode_string, format_float, parse_float,
    probabilistic::{Bloom, Sketch},
    timeseries::{Sample, SeriesOptions, SeriesWrite},
};
use nazo_state::{Change, Keyspace};
use std::{io, str::FromStr, time::Duration};

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn number<T: FromStr>(raw: &[u8]) -> io::Result<T> {
    std::str::from_utf8(raw)
        .ok()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| invalid("invalid numeric argument"))
}

fn pairs<'a, T>(
    args: &[&'a [u8]],
    first: impl Fn(&'a [u8]) -> io::Result<T>,
) -> io::Result<Vec<(T, &'a [u8])>> {
    let (pairs, rest) = args.as_chunks::<2>();
    if pairs.is_empty() || !rest.is_empty() {
        return Err(invalid("expected one or more pairs"));
    }
    pairs.iter().map(|&[a, b]| Ok((first(a)?, b))).collect()
}

fn optional(value: Option<Vec<u8>>) -> Reply {
    value.map_or(Reply::Null, Reply::Bytes)
}

fn optional_values(values: &[Option<&[u8]>]) -> Reply {
    Reply::List(
        values
            .iter()
            .map(|v| optional(v.map(<[u8]>::to_vec)))
            .collect(),
    )
}

fn count(value: impl TryInto<i64>) -> io::Result<Reply> {
    value
        .try_into()
        .map(Reply::Int)
        .map_err(|_| invalid("result exceeds i64"))
}

fn decimal(value: f64) -> Reply {
    Reply::Text(format_float(value).as_str().into())
}

fn scored(rows: Vec<(Vec<u8>, f64)>) -> Reply {
    Reply::List(
        rows.into_iter()
            .map(|(member, score)| Reply::List(vec![Reply::Bytes(member), decimal(score)]))
            .collect(),
    )
}

fn sample((timestamp, value): Sample) -> io::Result<Reply> {
    Ok(Reply::List(vec![count(timestamp)?, decimal(value)]))
}

pub(super) fn invoke<B: NativeBackend>(
    db: &Native<B>,
    method: &str,
    args: &[&[u8]],
) -> io::Result<Reply> {
    use Reply::{Bool, Bytes, Int, List, Null, Text};
    // DB 0 escapes binary keys beginning with FF, including catalog names.
    let db = Keyspace::select(db.backend(), 0);
    Ok(match (method, args) {
        ("get", [k]) => optional(db.get(k)?),
        ("set", [k, v]) => {
            db.set(k, v)?;
            Null
        }
        ("set", [k, v, ttl]) => {
            let ms = number::<std::num::NonZeroU64>(ttl)?.get();
            let deadline = db
                .backend()
                .native_time_instant()
                .checked_add(Duration::from_millis(ms))
                .ok_or_else(|| invalid("invalid expiration"))?;
            // A single update publishes both bytes and TTL, also for escaped strings.
            let value = encode_string(v).into_owned();
            db.backend()
                .native_indexed_update(k, WriteIntent::All, |_| {
                    (Change::until(value, deadline), ())
                })?;
            Null
        }
        ("delete", [k]) => Bool(db.del(k)?),
        ("exists", [k]) => Bool(db.exists(k)?),
        ("type", [k]) => Text(db.key_type(k)?.into()),
        ("mget", [_, ..]) => db.mread(args, optional_values)?,
        ("mset", _) => {
            db.mset(&pairs(args, Ok)?)?;
            Null
        }
        ("setnx", [k, v]) => Bool(db.set_nx(k, v)?),
        ("getdel", [k]) => optional(db.getdel(k)?),
        ("getset", [k, v]) => optional(db.getset(k, v)?),
        ("incr" | "decr", [k, rest @ ..]) if rest.len() <= 1 => {
            let delta = rest.first().map(|s| number(s)).transpose()?.unwrap_or(1);
            Int(if method == "incr" {
                db.incr(k, delta)?
            } else {
                db.decr(k, delta)?
            })
        }
        ("incrbyfloat", [k, delta]) => Text(db.incrbyfloat(k, delta)?),
        ("strlen", [k]) => count(db.strlen(k)?)?,
        ("append", [k, v]) => count(db.append(k, v)?)?,
        ("setrange", [k, offset, v]) => count(db.setrange(k, number(offset)?, v)?)?,
        ("getrange", [k, start, stop]) => Bytes(db.getrange(k, number(start)?, number(stop)?)?),
        ("ttl", [k]) => Int(db.ttl(k)?),
        ("pttl", [k]) => Int(db.pttl(k)?),
        ("expire", [k, seconds]) => Bool(db.expire(k, number(seconds)?)?),
        ("pexpire", [k, ms]) => Bool(db.pexpire(k, number(ms)?)?),
        ("persist", [k]) => Bool(db.persist(k)?),

        ("hget", [k, f]) => optional(db.hget(k, f)?),
        ("hset", [k, f, v]) => count(db.hset(k, f, v)?)?,
        ("hset", [k, fields @ ..]) => count(db.hset_multiple(k, &pairs(fields, Ok)?)?)?,
        ("hsetnx", [k, f, v]) => Bool(db.hset_nx(k, f, v)?),
        ("hexists", [k, f]) => Bool(db.hexists(k, f)?),
        ("hlen", [k]) => count(db.hlen(k)?)?,
        ("hdel", [k, fields @ ..]) if !fields.is_empty() => count(db.hdel(k, fields)?)?,
        ("hmget", [k, fields @ ..]) if !fields.is_empty() => {
            db.hread_fields(k, fields, optional_values)?
        }
        ("hgetall", [k]) => {
            let mut out = Vec::new();
            db.visit_hgetall(k, |field, value| {
                out.extend([Bytes(field.to_vec()), Bytes(value.to_vec())]);
                Ok(())
            })?;
            List(out)
        }

        ("lpush", [k, vs @ ..]) if !vs.is_empty() => count(db.lpush(k, vs)?)?,
        ("rpush", [k, vs @ ..]) if !vs.is_empty() => count(db.rpush(k, vs)?)?,
        ("llen", [k]) => count(db.llen(k)?)?,
        ("lpop", [k]) => optional(db.lpop(k)?),
        ("rpop", [k]) => optional(db.rpop(k)?),
        ("lindex", [k, i]) => optional(db.lindex(k, number(i)?)?),
        ("lrange", [k, start, stop]) => {
            let mut out = Vec::new();
            db.visit_lrange(k, number(start)?, number(stop)?, |value| {
                out.push(Bytes(value.to_vec()));
                Ok(())
            })?;
            List(out)
        }
        ("lrem", [k, n, v]) => count(db.lrem(k, number(n)?, v)?)?,
        ("ltrim", [k, start, stop]) => {
            db.ltrim(k, number(start)?, number(stop)?)?;
            Null
        }
        ("lset", [k, i, v]) => {
            db.lset(k, number(i)?, v)?;
            Null
        }

        ("sadd", [k, vs @ ..]) if !vs.is_empty() => count(db.sadd(k, vs)?)?,
        ("srem", [k, vs @ ..]) if !vs.is_empty() => count(db.srem(k, vs)?)?,
        ("scard", [k]) => count(db.scard(k)?)?,
        ("sismember", [k, v]) => Bool(db.sismember(k, v)?),
        ("smismember", [k, vs @ ..]) if !vs.is_empty() => {
            List(db.smismember(k, vs)?.into_iter().map(Bool).collect())
        }
        ("smembers", [k]) => {
            let mut out = Vec::new();
            db.visit_smembers(k, |value| {
                out.push(Bytes(value.to_vec()));
                Ok(())
            })?;
            List(out)
        }
        ("zadd", [k, score, member]) => count(db.zadd(k, member, parse_float(score)?)?)?,
        ("zadd", [k, entries @ ..]) => count(db.zadd_multiple(k, &pairs(entries, parse_float)?)?)?,
        ("zrem", [k, vs @ ..]) if !vs.is_empty() => count(db.zrem(k, vs)?)?,
        ("zcard", [k]) => count(db.zcard(k)?)?,
        ("zscore", [k, member]) => db.zscore(k, member)?.map_or(Null, decimal),
        ("zrange" | "zrange_withscores", [k, start, stop]) => {
            let mut out = Vec::new();
            db.visit_zrange(k, number(start)?, number(stop)?, |member, score| {
                let member = Bytes(member.to_vec());
                out.push(if method == "zrange" {
                    member
                } else {
                    List(vec![member, decimal(score)])
                });
                Ok(())
            })?;
            List(out)
        }
        ("zpopmin" | "zpopmax", [k, rest @ ..]) if rest.len() <= 1 => {
            let n = rest.first().map(|s| number(s)).transpose()?.unwrap_or(1);
            scored(db.zpop(k, n, method == "zpopmax")?)
        }
        ("geoadd", [k, lon, lat, member]) => {
            let point = GeoPoint::new(parse_float(lon)?, parse_float(lat)?)?;
            count(db.geoadd(k, &[(point, member)], Default::default())?.0)?
        }
        ("geopos", [k, member]) => db.geopos(k, member)?.map_or(Null, |p| {
            List(vec![decimal(p.longitude), decimal(p.latitude)])
        }),

        ("getbit", [k, offset]) => Bool(db.getbit(k, number(offset)?)?),
        ("setbit", [k, offset, value]) => {
            let bit = match *value {
                b"0" => false,
                b"1" => true,
                _ => return Err(invalid("expected bit 0 or 1")),
            };
            Bool(db.setbit_bounded(k, number(offset)?, bit, 512 * 1024 * 1024)?)
        }
        ("bitcount", [k]) => count(db.bitcount(k)?)?,
        ("pfadd", [k, elements @ ..]) => Bool(db.pfadd(k, elements)?),
        ("pfcount", [k]) => count(db.pfcount(k)?)?,
        ("arset", [k, i, values @ ..]) if !values.is_empty() => {
            count(db.arset(k, number(i)?, values)?)?
        }
        ("arget", [k, i]) => {
            db.read_array(k, |a| Ok(optional(a.get(number(i)?)?.map(<[u8]>::to_vec))))?
        }
        ("arcount", [k]) => db.read_array(k, |a| count(a.count()))?,
        ("ardel", [k, indices @ ..]) if !indices.is_empty() => {
            let indices = indices
                .iter()
                .map(|i| number(i))
                .collect::<io::Result<Vec<_>>>()?;
            count(db.ardel(k, &indices)?)?
        }

        ("xadd", [k, id, fields @ ..]) => {
            let id = db.xadd(k, id, &pairs(fields, Ok)?)?;
            Text(String::from_utf8(id).map_err(|_| io::ErrorKind::InvalidData)?)
        }
        ("xrange", [k, min, max, rest @ ..]) if rest.len() <= 1 => {
            let limit = rest.first().map(|s| number(s)).transpose()?;
            let mut rows = Vec::new();
            db.visit_xrange(k, min, max, limit, |id, fields| {
                let mut row = Vec::with_capacity(1 + 2 * fields.len());
                row.push(Bytes(id.to_vec()));
                for field in fields {
                    let (name, value) = field?;
                    row.extend([Bytes(name.to_vec()), Bytes(value.to_vec())]);
                }
                rows.push(List(row));
                Ok(())
            })?;
            List(rows)
        }
        ("xlen", [k]) => count(db.xlen(k)?)?,
        ("xdel", [k, ids @ ..]) if !ids.is_empty() => count(db.xdel(k, ids)?)?,
        ("xtrim", [k, n]) => {
            let trim = StreamTrim {
                threshold: StreamThreshold::MaxLen(number(n)?),
                approximate_limit: None,
            };
            count(db.xtrim(k, trim, StreamDeletePolicy::KeepReferences)?)?
        }

        ("json.get", [k, paths @ ..]) => optional(db.json_get_paths_raw(k, paths)?),
        ("json.set", [k, path, value]) => {
            Bool(db.json_set(k, &DocumentPath::parse(path)?, value, JsonSetMode::Set)?)
        }
        ("json.merge", [k, path, patch]) => {
            Bool(db.json_merge(k, &DocumentPath::parse(path)?, patch)?)
        }
        ("json.del", [k, path]) => count(db.json_del(k, &DocumentPath::parse(path)?)?)?,
        ("ts.add", [k, at, value]) => {
            let at =
                u64::try_from(number::<i64>(at)?).map_err(|_| invalid("negative timestamp"))?;
            count(db.ts_add(
                k,
                (at, parse_float(value)?),
                &SeriesOptions::default(),
                None,
                SeriesWrite::Add,
            )?)?
        }
        ("ts.get", [k]) => db.ts_read_samples(k, |series| series.last.map_or(Ok(Null), sample))?,
        ("ts.range", [k, from, to]) => {
            let (from, to) = (number::<u64>(from)?, number::<u64>(to)?);
            db.ts_read_samples(k, |series| {
                let mut out = Vec::new();
                let from = from.max(series.cutoff());
                for point in series.samples() {
                    let point = point?;
                    if point.0 > to {
                        break;
                    }
                    if point.0 >= from {
                        out.push(sample(point)?);
                    }
                }
                Ok(List(out))
            })?
        }
        ("ts.del", [k, from, to]) => count(db.ts_del(k, number(from)?, number(to)?)?)?,
        ("bf.add", [k, item]) => Bool(db.sketch_update(
            k,
            b'B',
            || Bloom::new(100, 0.01, 2, true).map(Sketch::Bloom),
            |s| match s {
                Sketch::Bloom(filter) => filter.add(item),
                _ => Err(invalid("expected Bloom filter")),
            },
        )?),
        ("bf.exists", [k, item]) => Bool(db.sketch_read(k, b'B', |s| {
            Ok(matches!(s, Some(Sketch::Bloom(filter)) if filter.contains(item)))
        })?),

        #[cfg(all(feature = "vector", target_pointer_width = "64"))]
        ("vadd" | "vsim", [k, arg, coords @ ..]) if !coords.is_empty() => {
            let vector = coords
                .iter()
                .map(|c| number::<f32>(c))
                .collect::<io::Result<Vec<_>>>()?;
            if method == "vadd" {
                Bool(db.vadd(k, arg, &vector)?)
            } else {
                scored(db.vsim(k, &vector, number(arg)?)?)
            }
        }
        #[cfg(all(feature = "vector", target_pointer_width = "64"))]
        ("vrem", [k, member]) => Bool(db.vrem(k, member)?),
        #[cfg(all(feature = "vector", target_pointer_width = "64"))]
        ("vcard", [k]) => count(db.vcard(k)?)?,
        #[cfg(all(feature = "vector", target_pointer_width = "64"))]
        ("vdim", [k]) => count(db.vdim(k)?)?,
        _ => return Err(invalid("unknown method or invalid argument count")),
    })
}
