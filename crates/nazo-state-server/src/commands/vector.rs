use super::{bulk, count, float, int, integer, invalid, item, score};
use crate::{
    resp::{self, Args},
    resp_codec::RespVersion,
};
use nazo_state::native::{
    MAX_VECTOR_DIMENSIONS, Native, NativeBackend, Quantization, VectorAdd, VectorFilter,
    VectorQuery, VectorSearch,
};
use std::io;

fn spec_error() -> io::Error {
    invalid("ERR invalid vector specification")
}
fn input(a: Args<'_>, pos: usize) -> io::Result<(Vec<f32>, usize)> {
    let format = a.get(pos).ok_or_else(spec_error)?;
    let raw = a.get(pos + 1).ok_or_else(spec_error)?;
    if format.eq_ignore_ascii_case(b"FP32") {
        if raw.is_empty() || !raw.len().is_multiple_of(4) || raw.len() / 4 > MAX_VECTOR_DIMENSIONS {
            return Err(spec_error());
        }
        return Ok((
            raw.as_chunks::<4>()
                .0
                .iter()
                .map(|&v| f32::from_le_bytes(v))
                .collect(),
            pos + 2,
        ));
    }
    if !format.eq_ignore_ascii_case(b"VALUES") {
        return Err(spec_error());
    }
    let dim: usize = integer(raw).map_err(|_| spec_error())?;
    if !(1..=MAX_VECTOR_DIMENSIONS).contains(&dim) || dim > a.len() - pos - 2 {
        return Err(spec_error());
    }
    let end = pos + 2 + dim;
    let values = (pos + 2..end)
        .map(|i| score(a.at(i)).map(|x| x as f32).map_err(|_| spec_error()))
        .collect::<io::Result<_>>()?;
    Ok((values, end))
}

fn add(
    db: &Native<impl NativeBackend>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<()> {
    let mut opts = VectorAdd::default();
    let pos = if a.at(2).eq_ignore_ascii_case(b"REDUCE") {
        opts.reduce = Some(integer(a.at(3)).map_err(|_| spec_error())?);
        4
    } else {
        2
    };
    let (values, mut i) = input(a, pos)?;
    let Some(member) = a.get(i) else {
        resp::wrong_arity(out, b"VADD");
        return Ok(());
    };
    i += 1;
    while i < a.len() {
        let opt = a.at(i);
        i += 1;
        if opt.eq_ignore_ascii_case(b"CAS") {
            continue;
        }
        if opt.eq_ignore_ascii_case(b"Q8") {
            opts.quantization = Quantization::Q8;
        } else if opt.eq_ignore_ascii_case(b"BIN") {
            opts.quantization = Quantization::Binary;
        } else if opt.eq_ignore_ascii_case(b"NOQUANT") {
            opts.quantization = Quantization::Float;
        } else if let Some(arg) = a.get(i) {
            if opt.eq_ignore_ascii_case(b"EF") {
                opts.ef = integer(arg).map_err(|_| invalid("ERR invalid EF"))?;
                if !VectorAdd::EF_RANGE.contains(&opts.ef) {
                    return Err(invalid("ERR invalid EF"));
                }
            } else if opt.eq_ignore_ascii_case(b"M") {
                opts.m = integer(arg).map_err(|_| invalid("ERR invalid M"))?;
                if !VectorAdd::M_RANGE.contains(&opts.m) {
                    return Err(invalid("ERR invalid M"));
                }
            } else if opt.eq_ignore_ascii_case(b"SETATTR") {
                opts.attr = Some(arg);
            } else {
                return Err(invalid("ERR invalid option after element"));
            }
            i += 1;
        } else {
            return Err(invalid("ERR invalid option after element"));
        }
    }
    resp::boolean(out, db.vadd_with(a.at(1), member, &values, opts)?, v);
    Ok(())
}

enum ParsedQuery<'a> {
    Element(&'a [u8]),
    Values(Vec<f32>),
}

fn parse_search(
    a: Args<'_>,
) -> io::Result<(
    ParsedQuery<'_>,
    VectorSearch<'static>,
    Option<VectorFilter>,
    bool,
)> {
    let (query, mut i) = if a.at(2).eq_ignore_ascii_case(b"ELE") {
        (ParsedQuery::Element(a.at(3)), 4)
    } else {
        let (raw, pos) = input(a, 2)?;
        (ParsedQuery::Values(raw), pos)
    };
    let mut opt = VectorSearch::default();
    let mut filter = None;
    let mut scores = false;
    while i < a.len() {
        let key = a.at(i);
        i += 1;
        if key.eq_ignore_ascii_case(b"WITHSCORES") {
            scores = true;
        } else if key.eq_ignore_ascii_case(b"WITHATTRIBS") {
            opt.attributes = true;
        } else if key.eq_ignore_ascii_case(b"TRUTH") {
            opt.truth = true;
        } else if key.eq_ignore_ascii_case(b"NOTHREAD") {
            continue;
        } else if let Some(arg) = a.get(i) {
            if key.eq_ignore_ascii_case(b"COUNT") {
                opt.count = integer(arg).map_err(|_| invalid("ERR invalid COUNT"))?;
                if opt.count == 0 {
                    return Err(invalid("ERR invalid COUNT"));
                }
            } else if key.eq_ignore_ascii_case(b"EPSILON") {
                opt.epsilon = score(arg).map_err(|_| invalid("ERR invalid EPSILON"))?;
                if opt.epsilon <= 0.0 {
                    return Err(invalid("ERR invalid EPSILON"));
                }
            } else if key.eq_ignore_ascii_case(b"EF") {
                opt.ef = integer(arg).map_err(|_| invalid("ERR invalid EF"))?;
                if !(1..=1000000).contains(&opt.ef) {
                    return Err(invalid("ERR invalid EF"));
                }
            } else if key.eq_ignore_ascii_case(b"FILTER-EF") {
                let n = integer(arg).map_err(|_| invalid("ERR invalid FILTER-EF"))?;
                if n == 0 {
                    return Err(invalid("ERR invalid FILTER-EF"));
                }
                opt.filter_ef = Some(n);
            } else if key.eq_ignore_ascii_case(b"FILTER") {
                filter = Some(VectorFilter::parse(arg)?);
            } else {
                return Err(invalid("ERR syntax error in VSIM command"));
            }
            i += 1;
        } else {
            return Err(invalid("ERR syntax error in VSIM command"));
        }
    }
    Ok((query, opt, filter, scores))
}

fn search(
    db: &Native<impl NativeBackend>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<()> {
    // Parse and compile options outside the shard guard so valid searches
    // perform a single physical lookup and count access once.
    let (parsed_query, mut opt, filter, scores) = match parse_search(a) {
        Ok(parsed) => parsed,
        Err(err) => {
            // Redis checks key type and existence before reporting syntax errors.
            if db.vcard(a.at(1))? == 0 {
                count(out, b'*', 0);
                return Ok(());
            }
            return Err(err);
        }
    };
    let query = match &parsed_query {
        ParsedQuery::Element(ele) => VectorQuery::Element(ele),
        ParsedQuery::Values(vals) => VectorQuery::Values(vals),
    };
    opt.filter = filter.as_ref();
    let Some(hits) = db.vsearch(a.at(1), query, &opt)? else {
        count(out, b'*', 0);
        return Ok(());
    };
    let is_map = v == RespVersion::Resp3 && (scores || opt.attributes);
    if is_map {
        resp::map_header(out, hits.len(), v);
    } else {
        count(
            out,
            b'*',
            hits.len() * (1 + usize::from(scores) + usize::from(opt.attributes)),
        );
    }
    for hit in hits {
        bulk(out, Some(&hit.member));
        if is_map && scores && opt.attributes {
            count(out, b'*', 2);
        }
        if scores {
            float(out, hit.score, v);
        }
        if opt.attributes {
            item(out, hit.attr.as_deref(), v);
        }
    }
    Ok(())
}

pub(super) fn execute(
    db: &Native<impl NativeBackend>,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<()> {
    let n = a.len();
    match verb {
        b"VADD" if n >= 5 => add(db, a, out, v)?,
        b"VSIM" if n >= 4 => search(db, a, out, v)?,
        b"VCARD" if n == 2 => int(out, db.vcard(a.at(1))? as i64),
        b"VDIM" if n == 2 => match db.vdim(a.at(1))? {
            0 => return Err(invalid("ERR key does not exist")),
            dim => int(out, dim as i64),
        },
        b"VREM" if n == 3 => resp::boolean(out, db.vrem(a.at(1), a.at(2))?, v),
        b"VISMEMBER" if n == 3 => resp::boolean(out, db.vismember(a.at(1), a.at(2))?, v),
        b"VGETATTR" if n == 3 => item(out, db.vgetattr(a.at(1), a.at(2))?.as_deref(), v),
        b"VSETATTR" if n == 4 => resp::boolean(out, db.vsetattr(a.at(1), a.at(2), a.at(3))?, v),
        b"VEMB" if n >= 3 => {
            if !a.tail(3).all(|arg| arg.eq_ignore_ascii_case(b"RAW")) {
                return Err(invalid("ERR invalid option"));
            }
            if n == 3 {
                if let Some(vals) = db.vemb(a.at(1), a.at(2))? {
                    count(out, b'*', vals.len());
                    for x in vals {
                        float(out, f64::from(x), v);
                    }
                } else {
                    item(out, None, v);
                }
            } else if let Some(raw) = db.vemb_raw(a.at(1), a.at(2))? {
                let q8 = raw.encoding == Quantization::Q8;
                count(out, b'*', 3 + usize::from(q8));
                resp::simple(out, raw.encoding.name());
                bulk(out, Some(&raw.data));
                float(out, f64::from(raw.norm), v);
                if q8 {
                    float(out, f64::from(raw.range), v);
                }
            } else {
                item(out, None, v);
            }
        }
        b"VLINKS" if n == 3 || n == 4 && a.at(3).eq_ignore_ascii_case(b"WITHSCORES") => {
            if let Some(layers) = db.vlinks(a.at(1), a.at(2))? {
                count(out, b'*', layers.len());
                for links in layers {
                    if n == 4 {
                        resp::map_header(out, links.len(), v);
                    } else {
                        count(out, b'*', links.len());
                    }
                    for (member, similarity) in links {
                        bulk(out, Some(&member));
                        if n == 4 {
                            float(out, similarity, v);
                        }
                    }
                }
            } else {
                item(out, None, v);
            }
        }
        b"VINFO" if n == 2 => {
            if let Some(info) = db.vinfo(a.at(1))? {
                resp::map_header(out, 9, v);
                resp::simple(out, "quant-type");
                resp::simple(out, info.encoding.name());
                for (name, number) in [
                    ("hnsw-m", info.m as u64),
                    ("vector-dim", info.dim as u64),
                    ("projection-input-dim", info.input as u64),
                    ("size", info.count as u64),
                    ("max-level", info.level as u64),
                    ("attributes-count", info.attrs as u64),
                    ("vset-uid", info.uid),
                    ("hnsw-max-node-uid", info.serial),
                ] {
                    resp::simple(out, name);
                    int(out, number as i64);
                }
            } else {
                out.extend_from_slice(resp::nil_array(v));
            }
        }
        b"VRANGE" if n == 4 || n == 5 => {
            let limit = if n == 5 {
                integer(a.at(4)).map_err(|_| invalid("ERR invalid COUNT value"))?
            } else {
                -1
            };
            let rows = db.vrange(a.at(1), a.at(2), a.at(3), limit)?;
            count(out, b'*', rows.len());
            for name in rows {
                bulk(out, Some(&name));
            }
        }
        b"VRANDMEMBER" if n == 2 || n == 3 => {
            let limit = if n == 3 {
                integer(a.at(2)).map_err(|_| invalid("ERR COUNT value is not an integer"))?
            } else {
                1
            };
            if limit == i64::MIN {
                return Err(invalid("ERR COUNT value is out of range"));
            }
            let rows = if limit == 0 {
                Vec::new()
            } else {
                db.vrandmember(a.at(1), limit)?
            };
            if n == 2 {
                item(out, rows.first().map(Vec::as_slice), v);
            } else {
                count(out, b'*', rows.len());
                for name in rows {
                    bulk(out, Some(&name));
                }
            }
        }
        _ => {
            resp::wrong_arity(out, verb);
        }
    }
    Ok(())
}
