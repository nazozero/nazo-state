//! Binary arguments stay borrowed until a native operation needs ownership.

use nazo_state::Change;
#[cfg(any(not(target_family = "wasm"), feature = "search"))]
use nazo_state::native::{DocumentPath, JsonSetMode};
use nazo_state::native::{
    GeoPoint, Native, NativeBackend, StreamAutoClaim, StreamDeletePolicy, StreamDelivery,
    StreamFieldsRef, StreamThreshold, StreamTrim, WriteIntent, encode_string, format_float,
    parse_float,
    probabilistic::{Bloom, Sketch},
    timeseries::{Sample, SeriesOptions, SeriesWrite},
};
use std::{io, str::FromStr, time::Duration};

pub(super) enum Reply {
    Null,
    Bytes(Vec<u8>),
    Text(String),
    Bool(bool),
    Int(i64),
    List(Vec<Reply>),
}

pub(super) fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

pub(super) fn number<T: FromStr>(raw: &[u8]) -> io::Result<T> {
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

fn bit(raw: &[u8]) -> io::Result<bool> {
    match raw {
        b"0" => Ok(false),
        b"1" => Ok(true),
        _ => Err(invalid("expected bit 0 or 1")),
    }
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

fn stream_entry(id: &[u8], fields: Option<StreamFieldsRef<'_>>) -> io::Result<Reply> {
    let mut row = Vec::with_capacity(fields.as_ref().map_or(2, |f| 1 + 2 * f.len()));
    row.push(Reply::Bytes(id.to_vec()));
    if let Some(fields) = fields {
        for field in fields {
            let (k, v) = field?;
            row.extend([Reply::Bytes(k.to_vec()), Reply::Bytes(v.to_vec())]);
        }
    } else {
        row.push(Reply::Null);
    }
    Ok(Reply::List(row))
}

// Publish the encoded value and its deadline in one indexed update across
// native commands and both browser stores.
pub(super) fn set_with_ttl(
    backend: &impl NativeBackend,
    key: &[u8],
    value: &[u8],
    ms: u64,
) -> io::Result<()> {
    let deadline = backend
        .native_time_instant()
        .checked_add(Duration::from_millis(ms))
        .ok_or_else(|| invalid("invalid expiration"))?;
    let value = encode_string(value).into_owned();
    backend.native_indexed_update(key, WriteIntent::All, |_| {
        (Change::until(value, deadline), ())
    })
}

pub(super) fn invoke<B: NativeBackend>(
    db: &Native<B>,
    method: &str,
    args: &[&[u8]],
) -> io::Result<Reply> {
    use Reply::{Bool, Bytes, Int, List, Null, Text};
    Ok(match (method, args) {
        #[cfg(not(target_family = "wasm"))]
        ("commit", _) => Bool(super::transaction::commit(db.backend(), args)?),
        ("get", [k]) => optional(db.get(k)?),
        ("mget", keys) => db.mread(keys, optional_values)?,
        ("set", [k, v]) => {
            db.set(k, v)?;
            Null
        }
        ("set", [k, v, ttl]) => {
            let ms = number::<std::num::NonZeroU64>(ttl)?.get();
            set_with_ttl(db.backend(), k, v, ms)?;
            Null
        }
        ("delete", [k]) => Bool(db.del(k)?),
        ("exists", [k]) => Bool(db.exists(k)?),
        ("type", [k]) => Text(db.key_type(k)?.into()),
        ("mset", _) => {
            db.mset(&pairs(args, Ok)?)?;
            Null
        }
        ("setnx", [k, v]) => Bool(db.set_nx(k, v)?),
        ("getdel", [k]) => optional(db.getdel(k)?),
        ("getset", [k, v]) => optional(db.getset(k, v)?),
        #[cfg(not(target_family = "wasm"))]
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
            let bit = bit(value)?;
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
                rows.push(stream_entry(id, Some(fields))?);
                Ok(())
            })?;
            List(rows)
        }
        ("xread", [limit, streams @ ..])
            if !streams.is_empty() && streams.len().is_multiple_of(2) =>
        {
            let (keys, ids) = streams.split_at(streams.len() / 2);
            let mut result = Vec::new();
            db.visit_xread(keys, ids, Some(number(limit)?), |key, records| {
                let entries = records
                    .map(|record| {
                        let (id, fields) = record?;
                        stream_entry(&id, Some(fields))
                    })
                    .collect::<io::Result<_>>()?;
                result.push(List(vec![Bytes(key.to_vec()), List(entries)]));
                Ok(())
            })?;
            List(result)
        }
        ("xgroup_create", [key, group, start, flag]) => {
            db.xgroup_create(key, group, start, bit(flag)?)?;
            Null
        }
        ("xgroup_destroy", [key, group]) => Bool(db.xgroup_destroy(key, group)?),
        ("xpending_count", [key, group]) => count(db.xpending(key, group)?.count)?,
        ("xack", [key, group, ids @ ..]) if !ids.is_empty() => count(db.xack(key, group, ids)?)?,
        ("xreadgroup", [key, group, consumer, after, limit, no_ack]) => {
            let mut rows = Vec::new();
            db.visit_xreadgroup(
                key,
                StreamDelivery {
                    group,
                    consumer,
                    after,
                    count: number(limit)?,
                    no_ack: bit(no_ack)?,
                },
                |id, fields| {
                    rows.push(stream_entry(id, fields)?);
                    Ok(())
                },
            )?;
            List(rows)
        }
        ("xautoclaim", [key, group, consumer, idle, start, limit]) => {
            let mut result = Vec::new();
            db.visit_xautoclaim(
                key,
                StreamAutoClaim {
                    group,
                    consumer,
                    min_idle_ms: number(idle)?,
                    start,
                    count: number(limit)?,
                    just_id: false,
                },
                |page| {
                    let mut rows = Vec::new();
                    for (id, fields) in page.entries {
                        rows.push(stream_entry(&id, Some(fields))?);
                    }
                    result.extend([
                        Bytes(page.next.to_vec()),
                        List(rows),
                        List(
                            page.deleted
                                .into_iter()
                                .map(|id| Bytes(id.to_vec()))
                                .collect(),
                        ),
                    ]);
                    Ok(())
                },
            )?;
            List(result)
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

        #[cfg(any(not(target_family = "wasm"), feature = "search"))]
        ("json.get", [k, paths @ ..]) => optional(db.json_get_paths_raw(k, paths)?),
        #[cfg(any(not(target_family = "wasm"), feature = "search"))]
        ("json.set", [k, path, value]) => {
            Bool(db.json_set(k, &DocumentPath::parse(path)?, value, JsonSetMode::Set)?)
        }
        #[cfg(any(not(target_family = "wasm"), feature = "search"))]
        ("json.merge", [k, path, patch]) => {
            Bool(db.json_merge(k, &DocumentPath::parse(path)?, patch)?)
        }
        #[cfg(any(not(target_family = "wasm"), feature = "search"))]
        ("json.del", [k, path]) => count(db.json_del(k, &DocumentPath::parse(path)?)?)?,
        ("ts.add", [k, at, value]) => {
            let at =
                u64::try_from(number::<i64>(at)?).map_err(|_| invalid("negative timestamp"))?;
            #[cfg(target_family = "wasm")]
            if at >= 1 << 53 {
                return Err(invalid("timestamp exceeds JS safe integer range"));
            }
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

#[cfg(feature = "search")]
use nazo_state::native::search::{Indexes, ShardStamp, ShardVisit};
#[cfg(feature = "search")]
pub(super) fn search(
    indexes: &mut Indexes,
    db: &impl NativeBackend,
    method: &str,
    args: &[&[u8]],
    snapshot: impl FnOnce(&[ShardStamp], &mut ShardVisit<'_>) -> io::Result<Vec<ShardStamp>>,
) -> io::Result<Reply> {
    match (method, args) {
        ("ft.create", [name, source, prefix, fields @ ..]) => {
            indexes.create(db, name, source, prefix, fields)?;
            Ok(Reply::Null)
        }
        ("ft.drop", [name]) => {
            indexes.drop_index(db, name)?;
            Ok(Reply::Null)
        }
        ("ft.list", []) => Ok(Reply::List(
            Indexes::list(db)?.into_iter().map(Reply::Bytes).collect(),
        )),
        ("ft.search", [name, expression, page @ ..]) => {
            let (offset, limit) = match page {
                [] => (0, 10),
                [offset, limit] => (number(offset)?, number(limit)?),
                _ => return Err(invalid("expected offset and limit")),
            };
            let (total, hits) = indexes.search(db, name, expression, offset, limit, snapshot)?;
            let mut result = Vec::with_capacity(hits.len() + 1);
            result.push(Reply::Int(total as i64));
            result.extend(hits.into_iter().map(|hit| {
                Reply::List(vec![
                    Reply::Bytes(hit.name.to_vec()),
                    Reply::Text(format_float(hit.score).as_str().into()),
                ])
            }));
            Ok(Reply::List(result))
        }
        _ => Err(invalid("invalid search operation or arguments")),
    }
}
