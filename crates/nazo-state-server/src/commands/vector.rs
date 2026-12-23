use super::{bulk, count, float, int, integer, invalid, item, score};
use crate::{
    resp::{self, Args},
    resp_codec::RespVersion,
};
use nazo_state::native::{
    MAX_VECTOR_DIMENSIONS, Native, NativeBackend, Quantization, VectorAdd, VectorFilter,
    VectorHitRef, VectorQuery, VectorRawRef, VectorSearch,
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

fn status(out: &mut Vec<u8>, s: &str) {
    out.push(b'+');
    out.extend_from_slice(s.as_bytes());
    out.extend_from_slice(b"\r\n");
}
fn map(out: &mut Vec<u8>, n: usize, v: RespVersion) {
    if v == RespVersion::Resp3 {
        count(out, b'%', n)
    } else {
        count(out, b'*', n * 2)
    }
}

fn add(
    db: &Native<impl NativeBackend>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    sink: &mut super::ReplySink<'_>,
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
                if !(1..=1000000).contains(&opts.ef) {
                    return Err(invalid("ERR invalid EF"));
                }
            } else if opt.eq_ignore_ascii_case(b"M") {
                opts.m = integer(arg).map_err(|_| invalid("ERR invalid M"))?;
                if !(4..=4096).contains(&opts.m) {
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
    let added = if sink.is_some() {
        db.vadd_with_bounded(
            a.at(1),
            member,
            &values,
            opts,
            crate::script_budget::SCRIPT_VALUE_BYTES,
            16 * 1024 * 1024,
        )?
    } else {
        db.vadd_with(a.at(1), member, &values, opts)?
    };
    super::scalar_boolean(sink, out, added, v);
    Ok(())
}

fn search(
    db: &Native<impl NativeBackend>,
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    sink: &mut super::ReplySink<'_>,
) -> io::Result<()> {
    // Redis checks the key type before parsing the query and its options.
    if db.vcard_mode(a.at(1), sink.is_some())? == 0 {
        #[cfg(feature = "lua")]
        if let Some(emit) = sink.as_deref_mut() {
            emit(out, crate::engine::ReadReply::Array(&[]));
            return Ok(());
        }
        count(out, b'*', 0);
        return Ok(());
    }
    let values;
    let (query, mut i) = if a.at(2).eq_ignore_ascii_case(b"ELE") {
        (VectorQuery::Element(a.at(3)), 4)
    } else {
        let (raw, pos) = input(a, 2)?;
        values = raw;
        (VectorQuery::Values(&values), pos)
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
    opt.filter = filter.as_ref();
    let bounded = sink.is_some();
    let budget = bounded.then_some((
        crate::script_budget::SCRIPT_COLLECTION_WORK,
        16 * 1024 * 1024,
        16 * 1024 * 1024,
        crate::script_budget::SCRIPT_FRAME_BYTES,
    ));
    db.with_vector_search(a.at(1), query, &opt, budget, |hits| {
        let Some(hits) = hits else {
            #[cfg(feature = "lua")]
            if let Some(emit) = sink.as_deref_mut() {
                emit(out, crate::engine::ReadReply::Array(&[]));
                return Ok(());
            }
            count(out, b'*', 0);
            return Ok(());
        };
        let page = VectorHits {
            rows: hits,
            scores,
            attributes: opt.attributes,
        };
        #[cfg(feature = "lua")]
        if let Some(emit) = sink.as_deref_mut() {
            if page.wire_bound(v).is_none() {
                return Err(invalid("ERR script command reply exceeds budget"));
            }
            emit(out, crate::engine::ReadReply::VectorHits(&page));
            return Ok(());
        }
        wire_vector_hits(out, &page, v);
        Ok(())
    })
}
pub struct VectorHits<'a> {
    pub(crate) rows: &'a [VectorHitRef<'a>],
    pub(crate) scores: bool,
    pub(crate) attributes: bool,
}
#[cfg(feature = "lua")]
impl VectorHits<'_> {
    pub(crate) fn wire_bound(&self, version: RespVersion) -> Option<usize> {
        let nodes_per_row = 1
            + usize::from(self.scores)
            + usize::from(self.attributes)
            + usize::from(version == RespVersion::Resp3 && self.scores && self.attributes);
        if self
            .rows
            .len()
            .saturating_mul(nodes_per_row)
            .saturating_add(1)
            > crate::script_budget::SCRIPT_ITEMS
        {
            return None;
        }
        let size = self.rows.iter().try_fold(8usize, |size, row| {
            size.checked_add(row.member.len())?
                .checked_add(row.attr.map_or(0, <[u8]>::len))?
                .checked_add(80)
        })?;
        (size <= crate::script_budget::SCRIPT_FRAME_BYTES).then_some(size)
    }
}
pub(crate) fn wire_vector_hits(out: &mut Vec<u8>, page: &VectorHits<'_>, v: RespVersion) {
    let is_map = v == RespVersion::Resp3 && (page.scores || page.attributes);
    if is_map {
        map(out, page.rows.len(), v);
    } else {
        count(
            out,
            b'*',
            page.rows.len() * (1 + usize::from(page.scores) + usize::from(page.attributes)),
        );
    }
    for hit in page.rows {
        bulk(out, Some(hit.member));
        if is_map && page.scores && page.attributes {
            count(out, b'*', 2);
        }
        if page.scores {
            float(out, hit.score, v);
        }
        if page.attributes {
            item(out, hit.attr, v);
        }
    }
}

pub struct VectorLinks<'a> {
    pub(crate) layers: &'a [Vec<VectorHitRef<'a>>],
    pub(crate) scores: bool,
}
#[cfg(feature = "lua")]
impl VectorLinks<'_> {
    pub(crate) fn wire_bound(&self, version: RespVersion) -> Option<usize> {
        let mut items = self.layers.len() + 1;
        let mut bytes = 8usize;
        for layer in self.layers {
            items = items.checked_add(layer.len().checked_mul(1 + usize::from(self.scores))?)?;
            if items > crate::script_budget::SCRIPT_ITEMS {
                return None;
            }
            bytes = bytes.checked_add(
                VectorHits {
                    rows: layer,
                    scores: self.scores,
                    attributes: false,
                }
                .wire_bound(version)?,
            )?;
        }
        (bytes <= crate::script_budget::SCRIPT_FRAME_BYTES).then_some(bytes)
    }
}
pub(crate) fn wire_vector_links(out: &mut Vec<u8>, page: &VectorLinks<'_>, v: RespVersion) {
    count(out, b'*', page.layers.len());
    for layer in page.layers {
        wire_vector_hits(
            out,
            &VectorHits {
                rows: layer,
                scores: page.scores,
                attributes: false,
            },
            v,
        );
    }
}

pub(crate) fn wire_vector_embedding(out: &mut Vec<u8>, values: &[f32], v: RespVersion) {
    count(out, b'*', values.len());
    for &x in values {
        float(out, f64::from(x), v);
    }
}

pub(crate) fn wire_vector_raw(out: &mut Vec<u8>, raw: &VectorRawRef<'_>, v: RespVersion) {
    let q8 = raw.encoding == Quantization::Q8;
    count(out, b'*', 3 + usize::from(q8));
    status(out, raw.encoding.name());
    bulk(out, Some(raw.data));
    float(out, f64::from(raw.norm), v);
    if q8 {
        float(out, f64::from(raw.range), v);
    }
}

pub(crate) fn vector_info_numbers(
    info: &nazo_state::native::VectorInfo,
) -> [(&'static str, u64); 8] {
    [
        ("hnsw-m", info.m as u64),
        ("vector-dim", info.dim as u64),
        ("projection-input-dim", info.input as u64),
        ("size", info.count as u64),
        ("max-level", info.level as u64),
        ("attributes-count", info.attrs as u64),
        ("vset-uid", info.uid),
        ("hnsw-max-node-uid", info.serial),
    ]
}
pub(crate) fn wire_vector_info(
    out: &mut Vec<u8>,
    info: &nazo_state::native::VectorInfo,
    v: RespVersion,
) {
    map(out, 9, v);
    status(out, "quant-type");
    status(out, info.encoding.name());
    for (name, number) in vector_info_numbers(info) {
        status(out, name);
        int(out, number as i64);
    }
}
pub(super) fn execute(
    db: &Native<impl NativeBackend>,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    sink: &mut super::ReplySink<'_>,
) -> io::Result<()> {
    let n = a.len();
    match verb {
        b"VADD" if n >= 5 => add(db, a, out, v, sink)?,
        b"VSIM" if n >= 4 => search(db, a, out, v, sink)?,
        b"VCARD" if n == 2 => {
            super::scalar_integer(sink, out, db.vcard_mode(a.at(1), sink.is_some())? as i64)
        }
        b"VDIM" if n == 2 => match db.vdim_mode(a.at(1), sink.is_some())? {
            0 => return Err(invalid("ERR key does not exist")),
            dim => super::scalar_integer(sink, out, dim as i64),
        },
        b"VREM" if n == 3 => {
            let changed = if sink.is_some() {
                db.vrem_bounded(
                    a.at(1),
                    a.at(2),
                    crate::script_budget::SCRIPT_VALUE_BYTES,
                    16 * 1024 * 1024,
                )?
            } else {
                db.vrem(a.at(1), a.at(2))?
            };
            super::scalar_boolean(sink, out, changed, v);
        }
        b"VISMEMBER" if n == 3 => super::scalar_boolean(
            sink,
            out,
            db.vismember_mode(a.at(1), a.at(2), sink.is_some())?,
            v,
        ),
        b"VGETATTR" if n == 3 => db.with_vector_attr(a.at(1), a.at(2), sink.is_some(), |attr| {
            super::scalar_item(sink, out, attr, v);
            Ok(())
        })?,
        b"VSETATTR" if n == 4 => {
            let changed = if sink.is_some() {
                db.vsetattr_bounded(
                    a.at(1),
                    a.at(2),
                    a.at(3),
                    crate::script_budget::SCRIPT_VALUE_BYTES,
                )?
            } else {
                db.vsetattr(a.at(1), a.at(2), a.at(3))?
            };
            super::scalar_boolean(sink, out, changed, v);
        }
        b"VEMB" if n >= 3 => {
            if !a.tail(3).all(|arg| arg.eq_ignore_ascii_case(b"RAW")) {
                return Err(invalid("ERR invalid option"));
            }
            if n == 3 {
                let bound = sink
                    .is_some()
                    .then_some(crate::script_budget::SCRIPT_ITEMS - 1);
                db.with_vector_embedding(a.at(1), a.at(2), bound, |values| {
                    let Some(values) = values else {
                        super::scalar_item(sink, out, None, v);
                        return Ok(());
                    };
                    #[cfg(feature = "lua")]
                    if let Some(emit) = sink.as_deref_mut() {
                        let mut values = values;
                        emit(out, crate::engine::ReadReply::VectorEmbedding(&mut values));
                        return Ok(());
                    }
                    wire_vector_embedding(out, &values, v);
                    Ok(())
                })?;
            } else {
                let bound = sink
                    .is_some()
                    .then_some(crate::script_budget::SCRIPT_FRAME_BYTES - 128);
                db.with_vector_raw(a.at(1), a.at(2), bound, |raw| {
                    let Some(raw) = raw else {
                        super::scalar_item(sink, out, None, v);
                        return Ok(());
                    };
                    #[cfg(feature = "lua")]
                    if let Some(emit) = sink.as_deref_mut() {
                        emit(out, crate::engine::ReadReply::VectorRaw(&raw));
                        return Ok(());
                    }
                    wire_vector_raw(out, &raw, v);
                    Ok(())
                })?;
            }
        }
        b"VLINKS" if n == 3 || n == 4 && a.at(3).eq_ignore_ascii_case(b"WITHSCORES") => {
            let budget = sink.is_some().then_some((
                crate::script_budget::SCRIPT_ITEMS,
                crate::script_budget::SCRIPT_FRAME_BYTES,
                16 * 1024 * 1024,
            ));
            db.with_vector_links(a.at(1), a.at(2), n == 4, budget, |layers| {
                let Some(layers) = layers else {
                    super::scalar_item(sink, out, None, v);
                    return Ok(());
                };
                let page = VectorLinks {
                    layers,
                    scores: n == 4,
                };
                #[cfg(feature = "lua")]
                if let Some(emit) = sink.as_deref_mut() {
                    if page.wire_bound(v).is_none() {
                        return Err(invalid("ERR script command reply exceeds budget"));
                    }
                    emit(out, crate::engine::ReadReply::VectorLinks(&page));
                    return Ok(());
                }
                wire_vector_links(out, &page, v);
                Ok(())
            })?;
        }
        b"VINFO" if n == 2 => {
            if let Some(info) = db.vinfo_mode(a.at(1), sink.is_some())? {
                #[cfg(feature = "lua")]
                if let Some(emit) = sink.as_deref_mut() {
                    emit(out, crate::engine::ReadReply::VectorInfo(&info));
                    return Ok(());
                }
                wire_vector_info(out, &info, v);
            } else {
                #[cfg(feature = "lua")]
                if let Some(emit) = sink.as_deref_mut() {
                    emit(out, crate::engine::ReadReply::Null);
                    return Ok(());
                }
                out.extend_from_slice(if v == RespVersion::Resp3 {
                    b"_\r\n"
                } else {
                    b"*-1\r\n"
                });
            }
        }
        b"VRANGE" if n == 4 || n == 5 => {
            let limit = if n == 5 {
                integer(a.at(4)).map_err(|_| invalid("ERR invalid COUNT value"))?
            } else {
                -1
            };
            let budget = sink.is_some().then_some((
                crate::script_budget::SCRIPT_ITEMS - 1,
                crate::script_budget::SCRIPT_FRAME_BYTES,
            ));
            db.with_vector_range(a.at(1), a.at(2), a.at(3), limit, budget, |rows| {
                #[cfg(feature = "lua")]
                if let Some(emit) = sink.as_deref_mut() {
                    let values: smallvec::SmallVec<[Option<&[u8]>; 8]> =
                        rows.iter().copied().map(Some).collect();
                    emit(out, crate::engine::ReadReply::Array(&values));
                    return Ok(());
                }
                count(out, b'*', rows.len());
                for name in rows {
                    bulk(out, Some(name));
                }
                Ok(())
            })?;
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
            if limit == 0 {
                #[cfg(feature = "lua")]
                if let Some(emit) = sink.as_deref_mut() {
                    emit(out, crate::engine::ReadReply::Array(&[]));
                    return Ok(());
                }
                count(out, b'*', 0);
                return Ok(());
            }
            let budget = sink.is_some().then_some((
                crate::script_budget::SCRIPT_ITEMS - 1,
                crate::script_budget::SCRIPT_FRAME_BYTES,
            ));
            db.with_vector_random(a.at(1), limit, budget, |rows| {
                if n == 2 {
                    super::scalar_item(sink, out, rows.first().copied(), v);
                } else {
                    #[cfg(feature = "lua")]
                    if let Some(emit) = sink.as_deref_mut() {
                        let values: smallvec::SmallVec<[Option<&[u8]>; 8]> =
                            rows.iter().copied().map(Some).collect();
                        emit(out, crate::engine::ReadReply::Array(&values));
                        return Ok(());
                    }
                    count(out, b'*', rows.len());
                    for name in rows {
                        bulk(out, Some(name));
                    }
                }
                Ok(())
            })?;
        }
        _ => {
            resp::wrong_arity(out, verb);
        }
    }
    Ok(())
}
