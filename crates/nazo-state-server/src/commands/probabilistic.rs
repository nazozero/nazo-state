mod digest;
use super::{Adapter, Args, Native, RespVersion, bulk, count, int, integer, invalid, resp};
use crate::engine::{Engine, NumberValue};
use nazo_state::native::probabilistic::{Bloom, CountMin, Cuckoo, Sketch, SketchError, TopK};
use std::io;

fn is(a: &[u8], b: &[u8]) -> bool {
    a.eq_ignore_ascii_case(b)
}
fn missing() -> io::Error {
    invalid("ERR not found")
}
fn number(a: &[u8]) -> io::Result<f64> {
    std::str::from_utf8(a)
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|v: &f64| v.is_finite())
        .ok_or_else(|| invalid("ERR bad error rate"))
}
use super::wire_boolean as flag;

fn check_query_work(
    sink: &super::ReplySink<'_>,
    args: Args<'_>,
    cost: impl FnOnce() -> (usize, usize),
) -> io::Result<()> {
    // Charge both repeated probes and repeated access to item bytes. Ordinary
    // requests do not compute either bound; script checks occur in the read view.
    if sink.is_some() {
        let (probes, byte_passes) = cost();
        let exceeds = (args.len() - 2).saturating_mul(probes)
            > crate::script_budget::SCRIPT_COLLECTION_WORK
            || byte_passes > 1
                && args
                    .tail(2)
                    .map(<[u8]>::len)
                    .sum::<usize>()
                    .saturating_mul(byte_passes)
                    > crate::script_budget::SCRIPT_VALUE_BYTES;
        if exceeds {
            return Err(invalid("ERR script sketch query exceeds work budget"));
        }
    }
    Ok(())
}

pub(crate) fn decimal(out: &mut Vec<u8>, n: f64, v: RespVersion) {
    let text = super::module_number::number_text(if n == 0. { 0. } else { n }, RespVersion::Resp3);
    if v == RespVersion::Resp3 {
        out.push(b',');
        out.extend_from_slice(text.as_bytes());
        out.extend_from_slice(b"\r\n");
    } else {
        bulk(out, Some(text.as_bytes()));
    }
}
fn emit_decimal(sink: &mut super::ReplySink<'_>, out: &mut Vec<u8>, value: f64, v: RespVersion) {
    #[cfg(feature = "lua")]
    if let Some(emit) = sink.as_deref_mut() {
        emit(out, crate::engine::ReadReply::SketchDouble(value));
        return;
    }
    let _ = sink;
    decimal(out, value, v);
}
fn emit_decimals(
    sink: &mut super::ReplySink<'_>,
    out: &mut Vec<u8>,
    values: &[f64],
    v: RespVersion,
) {
    #[cfg(feature = "lua")]
    if let Some(emit) = sink.as_deref_mut() {
        emit(out, crate::engine::ReadReply::SketchDoubles(values));
        return;
    }
    let _ = sink;
    wire_decimals(out, values, v);
}
pub(crate) fn wire_decimals(out: &mut Vec<u8>, values: &[f64], v: RespVersion) {
    count(out, b'*', values.len());
    for &value in values {
        decimal(out, value, v);
    }
}
fn field(out: &mut Vec<u8>, name: &str) {
    out.push(b'+');
    out.extend_from_slice(name.as_bytes());
    out.extend_from_slice(b"\r\n");
}
fn header(out: &mut Vec<u8>, n: usize, v: RespVersion) {
    count(
        out,
        if v == RespVersion::Resp3 { b'%' } else { b'*' },
        n * if v == RespVersion::Resp3 { 1 } else { 2 },
    );
}
#[derive(Clone, Copy)]
pub enum FlagKind {
    Bloom,
    Cuckoo { unique: bool },
}
impl FlagKind {
    pub(crate) fn number(self, value: &io::Result<bool>) -> Result<i64, &io::Error> {
        match value {
            Ok(b) => Ok(i64::from(*b)),
            Err(e) if matches!(self, Self::Cuckoo { .. }) && SketchError::Full.matches(e) => Ok(-1),
            Err(e) => Err(e),
        }
    }
    pub(crate) fn integer(self) -> bool {
        matches!(self, Self::Cuckoo { unique: true })
    }
}
pub(crate) fn wire_flags(
    out: &mut Vec<u8>,
    results: &[io::Result<bool>],
    multi: bool,
    kind: FlagKind,
    ver: RespVersion,
) {
    if multi {
        count(out, b'*', results.len());
    }
    for result in results {
        match kind.number(result) {
            Ok(v) if kind.integer() || ver == RespVersion::Resp2 => int(out, v),
            Ok(v) => flag(out, v > 0, ver),
            Err(e) => module_error(out, e),
        }
    }
}
fn emit_flags(
    sink: &mut super::ReplySink<'_>,
    out: &mut Vec<u8>,
    values: &[io::Result<bool>],
    multi: bool,
    kind: FlagKind,
    ver: RespVersion,
) {
    if !multi {
        match &values[0] {
            Ok(v) => super::scalar_boolean(sink, out, *v, ver),
            Err(e) => module_error(out, e),
        }
        return;
    }
    #[cfg(feature = "lua")]
    if let Some(emit) = sink.as_deref_mut() {
        emit(out, crate::engine::ReadReply::SketchFlags { values, kind });
        return;
    }
    wire_flags(out, values, true, kind, ver);
}
fn emit_sketch_numbers(
    sink: &mut super::ReplySink<'_>,
    out: &mut Vec<u8>,
    values: &[io::Result<u64>],
) {
    #[cfg(feature = "lua")]
    if let Some(emit) = sink.as_deref_mut() {
        emit(
            out,
            crate::engine::ReadReply::IntegerResults {
                values,
                module: true,
            },
        );
        return;
    }
    let _ = sink;
    super::wire_integer_results(out, values, true);
}
pub(crate) fn wire_info(
    out: &mut Vec<u8>,
    fields: &[(&str, Option<NumberValue>)],
    single: bool,
    v: RespVersion,
) {
    if !single || v == RespVersion::Resp3 {
        header(out, fields.len(), v);
    } else {
        count(out, b'*', 1);
    }
    for (name, val) in fields {
        if !single || v == RespVersion::Resp3 {
            field(out, name);
        }
        match val {
            Some(NumberValue::Unsigned(value)) => int(out, *value as i64),
            Some(NumberValue::Double(value)) => decimal(out, *value, v),
            None => out.extend_from_slice(resp::nil(v)),
        }
    }
}
fn emit_info(
    sink: &mut super::ReplySink<'_>,
    out: &mut Vec<u8>,
    fields: &[(&'static str, Option<NumberValue>)],
    single: bool,
    v: RespVersion,
) {
    #[cfg(feature = "lua")]
    if let Some(emit) = sink.as_deref_mut() {
        emit(out, crate::engine::ReadReply::SketchInfo { fields, single });
        return;
    }
    let _ = sink;
    wire_info(out, fields, single, v);
}
fn create_cuckoo(
    capacity: u64,
    bucket: u32,
    iterations: u32,
    expansion: u32,
    bounded: bool,
) -> io::Result<Cuckoo<'static>> {
    if bounded {
        Cuckoo::new_bounded(
            capacity,
            bucket,
            iterations,
            expansion,
            crate::script_budget::SCRIPT_VALUE_BYTES,
        )
    } else {
        Cuckoo::new(capacity, bucket, iterations, expansion)
    }
}
fn create_bloom(
    capacity: u64,
    error: f64,
    expansion: u32,
    scalable: bool,
    bounded: bool,
) -> io::Result<Bloom<'static>> {
    if bounded {
        Bloom::new_bounded(
            capacity,
            error,
            expansion,
            scalable,
            crate::script_budget::SCRIPT_VALUE_BYTES,
        )
    } else {
        Bloom::new(capacity, error, expansion, scalable)
    }
}
fn exists_error(error: io::Error, message: &'static str) -> io::Error {
    if SketchError::Exists.matches(&error) {
        invalid(message)
    } else {
        error
    }
}
fn module_error(out: &mut Vec<u8>, e: &io::Error) {
    if e.kind() == io::ErrorKind::InvalidInput {
        out.push(b'-');
        super::error(out, &e.to_string());
    } else {
        super::native_error(out, e);
    }
}
pub(super) fn execute<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    sink: &mut super::ReplySink<'_>,
) -> io::Result<bool> {
    let begin = out.len();
    match execute_inner(engine, verb, a, out, v, sink) {
        Ok(done) => Ok(done),
        Err(e) => {
            out.truncate(begin);
            module_error(out, &e);
            Ok(true)
        }
    }
}
fn execute_inner<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    sink: &mut super::ReplySink<'_>,
) -> io::Result<bool> {
    let n = a.len();
    let seeded = matches!(verb, b"TOPK._ADD_SEEDED" | b"TOPK._INCRBY_SEEDED");
    if seeded && !crate::replay::replaying() {
        return Ok(false);
    }
    if n < 2 {
        resp::wrong_arity(out, a.at(0));
        return Ok(true);
    }
    if verb.starts_with(b"TDIGEST.") {
        return digest::execute(engine, verb, a, out, v, sink);
    }
    if verb.starts_with(b"TOPK.") {
        return topk(engine, verb, a, out, v, seeded, sink);
    }
    if verb.starts_with(b"CMS.") {
        return count_min(engine, verb, a, out, v, sink);
    }
    if matches!(
        verb,
        b"BF.SCANDUMP" | b"CF.SCANDUMP" | b"BF.LOADCHUNK" | b"CF.LOADCHUNK"
    ) {
        return filter_dump(engine, verb, a, out, v, sink);
    }
    if verb.starts_with(b"BF.") {
        return bloom(engine, verb, a, out, v, sink);
    }
    if verb.starts_with(b"CF.") {
        return cuckoo(engine, verb, a, out, v, sink);
    }
    resp::wrong_arity(out, a.at(0));
    Ok(true)
}

pub struct SketchChunk<'a> {
    pub(crate) cursor: i64,
    pub(crate) data: Option<&'a [u8]>,
}
pub(crate) fn wire_sketch_chunk(out: &mut Vec<u8>, chunk: &SketchChunk<'_>, v: RespVersion) {
    count(out, b'*', 2);
    int(out, chunk.cursor);
    if let Some(bytes) = chunk.data {
        bulk(out, Some(bytes));
    } else {
        out.extend_from_slice(resp::nil(v));
    }
}
fn filter_dump<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    sink: &mut super::ReplySink<'_>,
) -> io::Result<bool> {
    let n = a.len();
    let db = Native::new(Adapter(engine));
    let key = a.at(1);
    let script = sink.is_some();
    match verb {
        b"BF.SCANDUMP" | b"CF.SCANDUMP" if n == 3 => {
            let cursor = integer(a.at(2)).map_err(|_| {
                invalid(if verb == b"CF.SCANDUMP" {
                    "Invalid position"
                } else {
                    "ERR invalid iterator"
                })
            })?;
            let kind = if verb == b"BF.SCANDUMP" { b'B' } else { b'C' };
            db.sketch_read_mode(key, kind, script, |s| {
                let value = s.ok_or_else(missing)?;
                let (next, data) = match &value {
                    Sketch::Bloom(b) => {
                        if script
                            && (b.filters().len() > crate::script_budget::SCRIPT_COLLECTION_WORK
                                || (cursor == 0
                                    && b.filters().len().saturating_mul(53).saturating_add(20)
                                        > crate::script_budget::SCRIPT_VALUE_BYTES))
                        {
                            return Err(invalid("ERR script sketch dump exceeds budget"));
                        }
                        let (n, data) = b.dump(cursor);
                        (n, Some(data))
                    }
                    Sketch::Cuckoo(c) => c.dump(cursor)?,
                    _ => unreachable!(),
                };
                let chunk = SketchChunk {
                    cursor: next,
                    data: data.as_deref(),
                };
                if script
                    && chunk
                        .data
                        .is_some_and(|bytes| bytes.len() > crate::script_budget::SCRIPT_VALUE_BYTES)
                {
                    return Err(invalid("ERR script command reply exceeds budget"));
                }
                #[cfg(feature = "lua")]
                if let Some(emit) = sink.as_deref_mut() {
                    emit(out, crate::engine::ReadReply::SketchChunk(&chunk));
                    return Ok(());
                }
                wire_sketch_chunk(out, &chunk, v);
                Ok(())
            })?;
        }
        b"BF.LOADCHUNK" | b"CF.LOADCHUNK" if n == 4 => {
            let cursor = integer::<i64>(a.at(2)).map_err(|_| invalid("Invalid position"))?;
            if cursor == 0 {
                return Err(invalid("Invalid position"));
            }
            let kind = if verb == b"BF.LOADCHUNK" { b'B' } else { b'C' };
            if cursor == 1 {
                let sketch = if kind == b'B' {
                    Sketch::Bloom(if script {
                        Bloom::from_dump_bounded(a.at(3), crate::script_budget::SCRIPT_VALUE_BYTES)?
                    } else {
                        Bloom::from_dump(a.at(3))?
                    })
                } else {
                    Sketch::Cuckoo(if script {
                        Cuckoo::from_dump_bounded(
                            a.at(3),
                            crate::script_budget::SCRIPT_VALUE_BYTES,
                        )?
                    } else {
                        Cuckoo::from_dump(a.at(3))?
                    })
                };
                db.sketch_create(key, sketch)?;
            } else {
                db.sketch_update(
                    key,
                    kind,
                    || Err(missing()),
                    |s| match s {
                        Sketch::Bloom(b) => {
                            if script && b.info().bytes > crate::script_budget::SCRIPT_VALUE_BYTES {
                                return Err(invalid("ERR script sketch exceeds value budget"));
                            }
                            b.load_chunk(cursor, a.at(3))
                        }
                        Sketch::Cuckoo(c) => {
                            if script && c.info().bytes > crate::script_budget::SCRIPT_VALUE_BYTES {
                                return Err(invalid("ERR script sketch exceeds value budget"));
                            }
                            c.load_chunk(cursor, a.at(3))
                        }
                        _ => unreachable!(),
                    },
                )?;
            }
            super::scalar_ok(sink, out);
        }
        _ => {
            resp::wrong_arity(out, a.at(0));
        }
    }
    Ok(true)
}

fn topk_increment(raw: &[u8]) -> io::Result<u32> {
    // The spaces in the wire error are significant.
    const INVALID_INCREMENT: &str = "TopK: increment must be an integer greater or equal to 0                            and smaller or equal to 100,000";
    integer::<u32>(raw)
        .ok()
        .filter(|n| *n <= 100_000)
        .ok_or_else(|| invalid(INVALID_INCREMENT))
}
#[derive(Clone, Copy)]
enum TopKUpdate {
    Add,
    Increment,
}

impl TopKUpdate {
    fn stride(self) -> usize {
        match self {
            Self::Add => 1,
            Self::Increment => 2,
        }
    }
}
type TopKReply = io::Result<Option<Vec<u8>>>;
fn apply_topk<const BOUNDED: bool>(
    t: &mut TopK<'_>,
    a: Args<'_>,
    first: usize,
    update: TopKUpdate,
    seed: u64,
) -> Vec<TopKReply> {
    t.set_seed(seed);
    let mut rows = Vec::new();
    let mut work = crate::script_budget::SCRIPT_COLLECTION_WORK;
    let mut bytes = crate::script_budget::SCRIPT_VALUE_BYTES;
    let mut reply_bytes = 0;
    for i in (first..a.len()).step_by(update.stride()) {
        let amount = if matches!(update, TopKUpdate::Increment) {
            match topk_increment(a.at(i + 1)) {
                Ok(amount) => amount,
                Err(error) => {
                    rows.push(Err(error));
                    break;
                }
            }
        } else {
            1
        };
        let row = if BOUNDED {
            t.add_bounded(
                a.at(i),
                amount,
                crate::script_budget::SCRIPT_VALUE_BYTES,
                &mut work,
                &mut bytes,
                &mut reply_bytes,
            )
        } else {
            Ok(t.add(a.at(i), amount))
        };
        let failed = row.is_err();
        rows.push(row);
        if failed {
            break;
        }
    }
    rows
}
#[cfg(feature = "replication")]
fn replicate_topk_prefix(
    a: Args<'_>,
    first: usize,
    update: TopKUpdate,
    seed: u64,
    rows: &[TopKReply],
) {
    // Updates stop at the first rejected increment, so only the last row can fail.
    let accepted = rows.len() - usize::from(rows.last().is_some_and(Result::is_err));
    if accepted != 0 {
        let command: &[u8] = match update {
            TopKUpdate::Add => b"TOPK._ADD_SEEDED",
            TopKUpdate::Increment => b"TOPK._INCRBY_SEEDED",
        };
        let arguments = accepted * update.stride();
        let seed = seed.to_string();
        let mut args = Vec::with_capacity(3 + arguments);
        args.extend([command, a.at(1), seed.as_bytes()]);
        args.extend(a.tail(first).take(arguments));
        crate::replication::effects::canonical(&args);
    }
}
pub(crate) fn topk_member(item: &[u8]) -> &[u8] {
    item.split(|b| *b == 0).next().unwrap_or_default()
}
pub(crate) fn wire_sketch_items(out: &mut Vec<u8>, rows: &[TopKReply], v: RespVersion) {
    count(out, b'*', rows.len());
    for row in rows {
        match row {
            Ok(Some(item)) => {
                bulk(out, Some(topk_member(item)));
            }
            Ok(None) => out.extend_from_slice(resp::nil(v)),
            Err(e) => module_error(out, e),
        }
    }
}
pub(crate) fn wire_sketch_list(out: &mut Vec<u8>, rows: &[(&[u8], u32)], with_count: bool) {
    count(out, b'*', rows.len() * if with_count { 2 } else { 1 });
    for (item, amount) in rows {
        bulk(out, Some(topk_member(item)));
        if with_count {
            int(out, i64::from(*amount));
        }
    }
}
fn topk<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    seeded: bool,
    sink: &mut super::ReplySink<'_>,
) -> io::Result<bool> {
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = a.at(1);
    match verb {
        b"TOPK.RESERVE" if n == 3 || n == 6 => {
            let parse = |at, message| {
                integer::<u32>(a.at(at))
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| invalid(message))
            };
            let k = parse(2, "TopK: invalid k")?;
            let (width, depth, decay) = if n == 6 {
                (
                    parse(3, "TopK: invalid width")?,
                    parse(4, "TopK: invalid depth")?,
                    number(a.at(5)).map_err(|_| {
                        invalid("TopK: invalid decay value. must be '<= 1' & '> 0'")
                    })?,
                )
            } else {
                (8, 7, 0.9)
            };
            let sketch = if sink.is_some() {
                TopK::new_bounded(
                    k,
                    width,
                    depth,
                    decay,
                    crate::script_budget::SCRIPT_VALUE_BYTES,
                )?
            } else {
                TopK::new(k, width, depth, decay)?
            };
            db.sketch_create(key, Sketch::TopK(sketch))
                .map_err(|e| exists_error(e, "TopK: key already exists"))?;
            super::scalar_ok(sink, out);
        }
        b"TOPK.ADD" | b"TOPK.INCRBY" | b"TOPK._ADD_SEEDED" | b"TOPK._INCRBY_SEEDED" => {
            let update = if matches!(verb, b"TOPK.INCRBY" | b"TOPK._INCRBY_SEEDED") {
                TopKUpdate::Increment
            } else {
                TopKUpdate::Add
            };
            let first = 2 + usize::from(seeded);
            if n <= first || !(n - first).is_multiple_of(update.stride()) {
                resp::wrong_arity(out, a.at(0));
                return Ok(true);
            }
            let seed = if seeded {
                integer::<i64>(a.at(2))
                    .ok()
                    .filter(|v| *v >= 0)
                    .ok_or_else(|| invalid("TopK: invalid seed"))? as u64
            } else {
                use std::hash::{BuildHasher, Hasher};
                std::collections::hash_map::RandomState::new()
                    .build_hasher()
                    .finish()
                    & i64::MAX as u64
            };
            let bounded = sink.is_some();
            if bounded && (n - first) / update.stride() >= crate::script_budget::SCRIPT_ITEMS {
                return Err(invalid("ERR script command reply exceeds budget"));
            }
            let mut rows = db.sketch_update(
                key,
                b'K',
                || Err(invalid("TopK: key does not exist")),
                |s| {
                    let Sketch::TopK(t) = s else { unreachable!() };
                    Ok(if bounded {
                        apply_topk::<true>(t, a, first, update, seed)
                    } else {
                        apply_topk::<false>(t, a, first, update, seed)
                    })
                },
            )?;
            #[cfg(feature = "replication")]
            if engine.replication_active() {
                replicate_topk_prefix(a, first, update, seed, &rows);
            }
            #[cfg(feature = "lua")]
            if let Some(emit) = sink.as_deref_mut() {
                emit(out, crate::engine::ReadReply::SketchItems(&mut rows));
                return Ok(true);
            }
            let _ = &mut rows;
            wire_sketch_items(out, &rows, v);
        }
        b"TOPK.QUERY" | b"TOPK.COUNT" if n >= 3 => db.sketch_read(key, b'K', |s| {
            let Some(Sketch::TopK(t)) = s else {
                return Err(invalid("TopK: key does not exist"));
            };
            let boolean = verb == b"TOPK.QUERY";
            check_query_work(sink, a, || {
                let depth = if boolean { 0 } else { t.depth as usize };
                (t.k as usize + depth, t.k as usize + depth + 1)
            })?;
            let values = a.tail(2).map(|item| {
                if boolean {
                    i64::from(t.contains(item))
                } else {
                    i64::from(t.count(item))
                }
            });
            super::numeric_list(sink, out, values, boolean, v);
            Ok(())
        })?,
        b"TOPK.LIST" if n == 2 || n == 3 => db.sketch_read(key, b'K', |s| {
            if n == 3 && !is(a.at(2), b"WITHCOUNT") {
                return Err(invalid("WITHCOUNT keyword expected"));
            }
            let Some(Sketch::TopK(t)) = s else {
                return Err(invalid("TopK: key does not exist"));
            };
            if sink.is_some() && t.k as usize > crate::script_budget::SCRIPT_COLLECTION_WORK {
                return Err(invalid("ERR script sketch query exceeds work budget"));
            }
            let rows = t.list();
            #[cfg(feature = "lua")]
            if let Some(emit) = sink.as_deref_mut() {
                emit(
                    out,
                    crate::engine::ReadReply::SketchList {
                        rows: &rows,
                        with_count: n == 3,
                    },
                );
                return Ok(());
            }
            wire_sketch_list(out, &rows, n == 3);
            Ok(())
        })?,
        b"TOPK.INFO" if n == 2 => db.sketch_read(key, b'K', |s| {
            let Some(Sketch::TopK(t)) = s else {
                return Err(invalid("TopK: key does not exist"));
            };
            let fields = [
                ("k", Some(NumberValue::Unsigned(u64::from(t.k)))),
                ("width", Some(NumberValue::Unsigned(u64::from(t.width)))),
                ("depth", Some(NumberValue::Unsigned(u64::from(t.depth)))),
                ("decay", Some(NumberValue::Double(t.decay))),
            ];
            emit_info(sink, out, &fields, false, v);
            Ok(())
        })?,
        _ => {
            resp::wrong_arity(out, a.at(0));
        }
    }
    Ok(true)
}

fn bloom_reserve(a: Args<'_>, bounded: bool) -> io::Result<Bloom<'static>> {
    let error = number(a.at(2))?;
    let capacity = integer(a.at(3))?;
    let (mut expansion, mut scalable) = (2, true);
    let mut explicit_expansion = false;
    let mut i = 4;
    while i < a.len() {
        if is(a.at(i), b"EXPANSION") {
            explicit_expansion = true;
            expansion = integer(a.get(i + 1).ok_or_else(|| invalid("ERR bad expansion"))?)
                .map_err(|_| invalid("ERR expansion must be in the range [0, 32768]"))?;
            i += 2;
        } else if is(a.at(i), b"NONSCALING") {
            scalable = false;
            i += 1;
        } else {
            return Err(invalid("ERR unknown argument received"));
        }
    }
    if !scalable && explicit_expansion && expansion != 0 {
        return Err(invalid("Nonscaling filters cannot expand"));
    }
    create_bloom(capacity, error, expansion, scalable, bounded)
}

struct BloomInsert {
    capacity: u64,
    error: f64,
    expansion: u32,
    scalable: bool,
    nocreate: bool,
    from: usize,
}
impl BloomInsert {
    fn parse(a: Args<'_>, insert: bool) -> io::Result<Self> {
        let n = a.len();
        let (mut capacity, mut error, mut expansion, mut scalable, mut nocreate) =
            (100, 0.01, 2, true, false);
        let mut from = 2;
        if insert {
            while from < n && !is(a.at(from), b"ITEMS") {
                let word = a.at(from);
                from += 1;
                if is(word, b"NONSCALING") {
                    scalable = false;
                    continue;
                }
                if is(word, b"NOCREATE") {
                    nocreate = true;
                    continue;
                }
                let arg = a
                    .get(from)
                    .ok_or_else(|| invalid("ERR unknown argument received"))?;
                from += 1;
                if is(word, b"CAPACITY") {
                    capacity = integer(arg)?;
                } else if is(word, b"ERROR") {
                    error = number(arg)?;
                } else if is(word, b"EXPANSION") {
                    expansion = integer(arg)?;
                } else {
                    return Err(invalid("ERR unknown argument received"));
                }
            }
            if from == n {
                return Err(invalid("ERR no items to insert"));
            }
            from += 1;
        }
        Ok(Self {
            capacity,
            error,
            expansion,
            scalable,
            nocreate,
            from,
        })
    }
}
fn bloom<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    sink: &mut super::ReplySink<'_>,
) -> io::Result<bool> {
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = a.at(1);
    match verb {
        b"BF.RESERVE" if n >= 4 => {
            db.sketch_create(key, Sketch::Bloom(bloom_reserve(a, sink.is_some())?))?;
            super::scalar_ok(sink, out);
        }
        b"BF.ADD" | b"BF.MADD" | b"BF.INSERT" => {
            let valid_arity = match verb {
                b"BF.ADD" => n == 3,
                b"BF.MADD" => n >= 3,
                _ => n >= 4,
            };
            if !valid_arity {
                resp::wrong_arity(out, a.at(0));
                return Ok(true);
            }
            let BloomInsert {
                capacity,
                error,
                expansion,
                scalable,
                nocreate,
                from,
            } = BloomInsert::parse(a, verb == b"BF.INSERT")?;
            let bounded = sink.is_some();
            if bounded && n - from >= crate::script_budget::SCRIPT_ITEMS {
                return Err(invalid("ERR script command reply exceeds budget"));
            }
            let values = db.sketch_update(
                key,
                b'B',
                || {
                    if nocreate {
                        Err(missing())
                    } else {
                        Ok(Sketch::Bloom(create_bloom(
                            capacity, error, expansion, scalable, bounded,
                        )?))
                    }
                },
                |sketch| {
                    let Sketch::Bloom(filter) = sketch else {
                        unreachable!()
                    };
                    let mut values = Vec::new();
                    let mut work = crate::script_budget::SCRIPT_COLLECTION_WORK;
                    let mut bytes = crate::script_budget::SCRIPT_VALUE_BYTES;
                    if bounded && filter.info().bytes > bytes {
                        return Err(invalid("ERR script sketch exceeds value budget"));
                    }
                    for item in a.tail(from) {
                        let status = if bounded {
                            // Two hashes, a membership scan across layers, then a
                            // write to the last (possibly newly grown) layer.
                            let probes = filter
                                .filters()
                                .iter()
                                .map(|f| f.hashes as usize)
                                .sum::<usize>()
                                .saturating_add(
                                    filter.filters().last().map_or(0, |f| f.hashes as usize + 1),
                                );
                            if let (Some(next), Some(left)) = (
                                work.checked_sub(probes),
                                bytes.checked_sub(item.len().saturating_mul(2)),
                            ) {
                                work = next;
                                bytes = left;
                                filter.add_bounded(item, crate::script_budget::SCRIPT_VALUE_BYTES)
                            } else {
                                Err(invalid("ERR script sketch update exceeds work budget"))
                            }
                        } else {
                            filter.add(item)
                        };
                        let failed = status.is_err();
                        values.push(status);
                        if failed {
                            break;
                        }
                    }
                    Ok(values)
                },
            )?;
            emit_flags(sink, out, &values, verb != b"BF.ADD", FlagKind::Bloom, v);
        }
        b"BF.EXISTS" | b"BF.MEXISTS" if n >= 3 => {
            if verb == b"BF.EXISTS" && n != 3 {
                resp::wrong_arity(out, a.at(0));
                return Ok(true);
            }
            let multi = verb == b"BF.MEXISTS";
            let mut emit = |filter: Option<Bloom<'_>>| -> io::Result<()> {
                check_query_work(sink, a, || {
                    (
                        filter.as_ref().map_or(0, |f| {
                            f.filters().iter().map(|level| level.hashes as usize).sum()
                        }),
                        2,
                    )
                })?;
                let contains = |item| filter.as_ref().is_some_and(|f| f.contains(item));
                if multi {
                    super::numeric_list(
                        sink,
                        out,
                        a.tail(2).map(|item| i64::from(contains(item))),
                        true,
                        v,
                    );
                } else {
                    super::scalar_boolean(sink, out, contains(a.at(2)), v);
                }
                Ok(())
            };
            let result = db.sketch_read(key, b'B', |sketch| {
                emit(sketch.map(|s| {
                    let Sketch::Bloom(b) = s else { unreachable!() };
                    b
                }))
            });
            if result
                .as_ref()
                .is_err_and(|e| SketchError::WrongType.matches(e))
            {
                emit(None)?;
            } else {
                result?;
            }
        }
        b"BF.CARD" if n == 2 => db.sketch_read(key, b'B', |s| {
            let val = match s {
                Some(Sketch::Bloom(b)) => b.info().items,
                _ => 0,
            };
            super::scalar_integer(sink, out, val as i64);
            Ok(())
        })?,
        b"BF.DEBUG" if n == 2 => db.sketch_read(key, b'B', |s| {
            let Some(Sketch::Bloom(filter)) = s else {
                return Err(missing());
            };
            if sink.is_some() && filter.filters().len() + 2 > crate::script_budget::SCRIPT_ITEMS {
                return Err(invalid("ERR script command reply exceeds budget"));
            }
            let rows = filter.debug();
            #[cfg(feature = "lua")]
            if let Some(emit) = sink.as_deref_mut() {
                let values: smallvec::SmallVec<[Option<&[u8]>; 8]> =
                    rows.iter().map(|row| Some(row.as_bytes())).collect();
                emit(out, crate::engine::ReadReply::Array(&values));
                return Ok(());
            }
            count(out, b'*', rows.len());
            for row in rows {
                bulk(out, Some(row.as_bytes()));
            }
            Ok(())
        })?,
        b"BF.INFO" if n == 2 || n == 3 => db.sketch_read(key, b'B', |s| {
            let Some(Sketch::Bloom(b)) = s else {
                return Err(missing());
            };
            let info = b.info();
            let fields = [
                ("CAPACITY", "Capacity", Some(info.capacity)),
                ("SIZE", "Size", Some(info.bytes as u64)),
                ("FILTERS", "Number of filters", Some(info.filters as u64)),
                ("ITEMS", "Number of items inserted", Some(info.items)),
                ("EXPANSION", "Expansion rate", info.expansion.map(u64::from)),
            ];
            let selected: smallvec::SmallVec<[(&'static str, Option<NumberValue>); 8]> = fields
                .into_iter()
                .filter(|p| n == 2 || is(a.at(2), p.0.as_bytes()))
                .map(|(_, name, value)| (name, value.map(NumberValue::Unsigned)))
                .collect();
            if selected.is_empty() {
                return Err(invalid("ERR Invalid information value"));
            }
            emit_info(sink, out, &selected, n != 2, v);
            Ok(())
        })?,
        _ => {
            resp::wrong_arity(out, a.at(0));
        }
    }
    Ok(true)
}

fn cuckoo_reserve(a: Args<'_>, bounded: bool) -> io::Result<Cuckoo<'static>> {
    let capacity = integer(a.at(2))?;
    let (mut bucket, mut iterations, mut expansion) = (2, 20, 1);
    let mut i = 3;
    while i < a.len() {
        let val = integer(
            a.get(i + 1)
                .ok_or_else(|| invalid("ERR unknown argument"))?,
        )?;
        if is(a.at(i), b"BUCKETSIZE") {
            bucket = val;
        } else if is(a.at(i), b"MAXITERATIONS") {
            iterations = val;
        } else if is(a.at(i), b"EXPANSION") {
            expansion = val;
        } else {
            return Err(invalid("ERR unknown argument"));
        }
        i += 2;
    }
    create_cuckoo(capacity, bucket, iterations, expansion, bounded)
}

struct CuckooInsert {
    capacity: u64,
    nocreate: bool,
    from: usize,
}
impl CuckooInsert {
    fn parse(a: Args<'_>, insert: bool) -> io::Result<Self> {
        let n = a.len();
        let mut capacity = 1024;
        let mut nocreate = false;
        let mut from = 2;
        if insert {
            while from < n && !is(a.at(from), b"ITEMS") {
                let opt = a.at(from);
                from += 1;
                if is(opt, b"NOCREATE") {
                    nocreate = true;
                } else if is(opt, b"CAPACITY") {
                    capacity =
                        integer(a.get(from).ok_or_else(|| invalid("ERR unknown argument"))?)?;
                    from += 1;
                } else {
                    return Err(invalid("ERR unknown argument"));
                }
            }
            if from == n {
                return Err(invalid("ERR no items to insert"));
            }
            from += 1;
        }
        Ok(Self {
            capacity,
            nocreate,
            from,
        })
    }
}
fn cuckoo<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    sink: &mut super::ReplySink<'_>,
) -> io::Result<bool> {
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = a.at(1);
    match verb {
        b"CF.DEBUG" if n == 2 => db.sketch_read(key, b'C', |s| {
            let Some(Sketch::Cuckoo(c)) = s else {
                return Err(missing());
            };
            super::scalar_item(sink, out, Some(c.debug().as_bytes()), v);
            Ok(())
        })?,
        b"CF.RESERVE" if n >= 3 => {
            db.sketch_create(key, Sketch::Cuckoo(cuckoo_reserve(a, sink.is_some())?))?;
            super::scalar_ok(sink, out);
        }
        b"CF.ADD" | b"CF.ADDNX" | b"CF.INSERT" | b"CF.INSERTNX" => {
            let insert = verb.starts_with(b"CF.INSERT");
            if (insert && n < 4) || (!insert && n != 3) {
                resp::wrong_arity(out, a.at(0));
                return Ok(true);
            }
            let unique = verb.ends_with(b"NX");

            let CuckooInsert {
                capacity,
                nocreate,
                from,
            } = CuckooInsert::parse(a, insert)?;
            let bounded = sink.is_some();
            if bounded && n - from >= crate::script_budget::SCRIPT_ITEMS {
                return Err(invalid("ERR script command reply exceeds budget"));
            }
            let result = db.sketch_update(
                key,
                b'C',
                || {
                    if nocreate {
                        Err(missing())
                    } else {
                        Ok(Sketch::Cuckoo(create_cuckoo(capacity, 2, 20, 1, bounded)?))
                    }
                },
                |s| {
                    let Sketch::Cuckoo(filter) = s else {
                        unreachable!()
                    };
                    if bounded {
                        let mut work = crate::script_budget::SCRIPT_COLLECTION_WORK;
                        let mut bytes = crate::script_budget::SCRIPT_VALUE_BYTES;
                        Ok(a.tail(from)
                            .map(|item| {
                                bytes = bytes
                                    .checked_sub(item.len().saturating_mul(if unique {
                                        2
                                    } else {
                                        1
                                    }))
                                    .ok_or_else(|| {
                                        invalid("ERR script sketch update exceeds work budget")
                                    })?;
                                filter.add_bounded(
                                    item,
                                    unique,
                                    crate::script_budget::SCRIPT_VALUE_BYTES,
                                    &mut work,
                                )
                            })
                            .collect::<Vec<_>>())
                    } else {
                        Ok(a.tail(from)
                            .map(|item| filter.add(item, unique))
                            .collect::<Vec<_>>())
                    }
                },
            )?;
            emit_flags(
                sink,
                out,
                &result,
                insert,
                if insert {
                    FlagKind::Cuckoo { unique }
                } else {
                    FlagKind::Bloom
                },
                v,
            );
        }
        b"CF.EXISTS" | b"CF.MEXISTS" | b"CF.COUNT" if n >= 3 => {
            let multi = verb == b"CF.MEXISTS";
            if !multi && n != 3 {
                resp::wrong_arity(out, a.at(0));
                return Ok(true);
            }
            let mut emit = |filter: Option<Cuckoo<'_>>| -> io::Result<()> {
                check_query_work(sink, a, || {
                    (
                        filter.as_ref().map_or(0, |f| {
                            f.filters()
                                .len()
                                .saturating_mul(f.bucket_size as usize)
                                .saturating_mul(2)
                        }),
                        1,
                    )
                })?;
                let member_count = |item| filter.as_ref().map_or(0, |f| f.count(item) as i64);
                if multi {
                    super::numeric_list(
                        sink,
                        out,
                        a.tail(2).map(|item| i64::from(member_count(item) != 0)),
                        true,
                        v,
                    );
                } else if verb == b"CF.COUNT" {
                    super::scalar_integer(sink, out, member_count(a.at(2)));
                } else {
                    super::scalar_boolean(sink, out, member_count(a.at(2)) != 0, v);
                }
                Ok(())
            };
            let result = db.sketch_read(key, b'C', |sketch| {
                emit(sketch.map(|s| {
                    let Sketch::Cuckoo(b) = s else { unreachable!() };
                    b
                }))
            });
            if result
                .as_ref()
                .is_err_and(|e| SketchError::WrongType.matches(e))
            {
                emit(None)?;
            } else {
                result?;
            }
        }
        b"CF.DEL" if n == 3 => {
            let result = db.sketch_update(
                key,
                b'C',
                || Err(invalid("Not found")),
                |s| {
                    let Sketch::Cuckoo(b) = s else { unreachable!() };
                    if sink.is_some() {
                        b.delete_bounded(
                            a.at(2),
                            crate::script_budget::SCRIPT_VALUE_BYTES,
                            crate::script_budget::SCRIPT_COLLECTION_WORK,
                        )
                    } else {
                        Ok(b.delete(a.at(2)))
                    }
                },
            )?;
            super::scalar_boolean(sink, out, result, v);
        }
        b"CF.COMPACT" if n == 2 => {
            db.sketch_update(
                key,
                b'C',
                || Err(invalid("Cuckoo filter was not found")),
                |s| {
                    let Sketch::Cuckoo(b) = s else { unreachable!() };
                    if sink.is_some() {
                        b.compact_bounded(
                            true,
                            crate::script_budget::SCRIPT_VALUE_BYTES,
                            crate::script_budget::SCRIPT_COLLECTION_WORK,
                        )
                    } else {
                        b.compact(true);
                        Ok(())
                    }
                },
            )
            .map_err(|e| {
                if SketchError::WrongType.matches(&e) {
                    invalid("Cuckoo filter was not found")
                } else {
                    e
                }
            })?;
            super::scalar_ok(sink, out);
        }
        b"CF.INFO" if n == 2 => db.sketch_read(key, b'C', |s| {
            let Some(Sketch::Cuckoo(b)) = s else {
                return Err(missing());
            };
            let info = b.info();
            let fields = [
                ("Size", info.bytes as u64),
                ("Number of buckets", info.buckets),
                ("Number of filters", info.filters as u64),
                ("Number of items inserted", b.items),
                ("Number of items deleted", b.deleted),
                ("Bucket size", u64::from(b.bucket_size)),
                ("Expansion rate", u64::from(b.expansion)),
                ("Max iterations", u64::from(b.iterations)),
            ]
            .map(|(name, value)| (name, Some(NumberValue::Unsigned(value))));
            emit_info(sink, out, &fields, false, v);
            Ok(())
        })?,
        _ => {
            resp::wrong_arity(out, a.at(0));
        }
    }
    Ok(true)
}

fn cms_dimensions(a: Args<'_>, verb: &[u8]) -> io::Result<(u32, u32, u32)> {
    let n = a.len();
    let (width, depth) = if verb == b"CMS.INITBYDIM" {
        (
            integer::<u32>(a.at(2))
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| invalid("CMS: invalid width"))?,
            integer::<u32>(a.at(3))
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| invalid("CMS: invalid depth"))?,
        )
    } else {
        let error = number(a.at(2))
            .ok()
            .filter(|v| *v > 0. && *v < 1.)
            .ok_or_else(|| invalid("CMS: invalid overestimation value"))?;
        let probability = number(a.at(3))
            .ok()
            .filter(|v| *v > 0. && *v < 1.)
            .ok_or_else(|| invalid("CMS: invalid prob value"))?;
        (
            (2. / error).ceil() as u32,
            ((probability as f32).log10() / 0.5f32.log10()).ceil() as u32,
        )
    };
    let cell = if n == 4 {
        4
    } else if is(a.at(4), b"CELL_SIZE") {
        integer(a.at(5)).map_err(|_| invalid("CMS: CELL_SIZE must be 1, 2, 4 or 8"))?
    } else {
        return Err(invalid("CMS: unknown argument"));
    };
    Ok((width, depth, cell))
}
fn count_min<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    sink: &mut super::ReplySink<'_>,
) -> io::Result<bool> {
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = a.at(1);
    match verb {
        b"CMS.INITBYDIM" | b"CMS.INITBYPROB" if n == 4 || n == 6 => {
            let (width, depth, cell) = cms_dimensions(a, verb)?;
            let sketch = if sink.is_some() {
                CountMin::new_bounded(width, depth, cell, crate::script_budget::SCRIPT_VALUE_BYTES)?
            } else {
                CountMin::new(width, depth, cell)?
            };
            db.sketch_create(key, Sketch::CountMin(sketch))
                .map_err(|e| exists_error(e, "CMS: key already exists"))?;
            super::scalar_ok(sink, out);
        }
        b"CMS.QUERY" if n >= 3 => db.sketch_read_mode(key, b'M', sink.is_some(), |s| {
            let Some(Sketch::CountMin(c)) = s else {
                return Err(invalid("CMS: key does not exist"));
            };
            check_query_work(sink, a, || (c.depth as usize, c.depth as usize))?;
            super::numeric_list(
                sink,
                out,
                a.tail(2).map(|item| c.query(item) as i64),
                false,
                v,
            );
            Ok(())
        })?,
        b"CMS.INCRBY" if n >= 4 && n.is_multiple_of(2) => {
            let bounded = sink.is_some();
            if bounded && (n - 2) / 2 >= crate::script_budget::SCRIPT_ITEMS {
                return Err(invalid("ERR script command reply exceeds budget"));
            }
            let results = db.sketch_update(
                key,
                b'M',
                || Err(invalid("CMS: key does not exist")),
                |s| {
                    let Sketch::CountMin(c) = s else {
                        unreachable!()
                    };
                    let increments = (2..n)
                        .step_by(2)
                        .map(|i| {
                            integer(a.at(i + 1))
                                .map(|amount| (a.at(i), amount))
                                .map_err(|_| invalid("CMS: Cannot parse number"))
                        })
                        .collect::<io::Result<Vec<_>>>()?;
                    if bounded {
                        if c.cells().len().saturating_add(26)
                            > crate::script_budget::SCRIPT_VALUE_BYTES
                        {
                            return Err(invalid("ERR script sketch exceeds value budget"));
                        }
                        let mut work = crate::script_budget::SCRIPT_COLLECTION_WORK;
                        let mut bytes = crate::script_budget::SCRIPT_VALUE_BYTES;
                        let probes = (c.depth as usize).saturating_mul(2);
                        Ok(increments
                            .into_iter()
                            .map(|(item, n)| {
                                work = work.checked_sub(probes).ok_or_else(|| {
                                    invalid("ERR script sketch update exceeds work budget")
                                })?;
                                bytes = bytes
                                    .checked_sub(item.len().saturating_mul(probes))
                                    .ok_or_else(|| {
                                        invalid("ERR script sketch update exceeds work budget")
                                    })?;
                                c.increment(item, n)
                            })
                            .collect::<Vec<_>>())
                    } else {
                        Ok(increments
                            .into_iter()
                            .map(|(item, n)| c.increment(item, n))
                            .collect::<Vec<_>>())
                    }
                },
            )?;
            emit_sketch_numbers(sink, out, &results);
        }
        b"CMS.INFO" if n == 2 => db.sketch_read_mode(key, b'M', sink.is_some(), |s| {
            let Some(Sketch::CountMin(c)) = s else {
                return Err(invalid("CMS: key does not exist"));
            };
            let fields = [
                ("width", u64::from(c.width)),
                ("depth", u64::from(c.depth)),
                ("count", c.count),
                ("cell_size", u64::from(c.cell_size)),
            ]
            .map(|(key, n)| (key, Some(NumberValue::Unsigned(n))));
            emit_info(sink, out, &fields, false, v);
            Ok(())
        })?,
        b"CMS.MERGE" if n >= 4 => {
            let num = integer::<usize>(a.at(2))?;
            if num == 0 || num > n - 3 {
                return Err(invalid("CMS: wrong number of keys"));
            }
            let weights = if n == num + 3 {
                vec![1; num]
            } else if n == 2 * num + 4 && is(a.at(num + 3), b"WEIGHTS") {
                a.tail(num + 4)
                    .map(integer)
                    .collect::<io::Result<Vec<_>>>()?
            } else {
                return Err(invalid("CMS: wrong number of arguments"));
            };
            let sources: Vec<_> = a.tail(3).take(num).zip(weights).collect();
            if sink.is_some() {
                db.cms_merge_bounded(
                    key,
                    &sources,
                    crate::script_budget::SCRIPT_VALUE_BYTES,
                    crate::script_budget::SCRIPT_COLLECTION_WORK,
                )?;
            } else {
                db.cms_merge(key, &sources)?;
            }
            super::scalar_ok(sink, out);
        }
        _ => {
            resp::wrong_arity(out, a.at(0));
        }
    }
    Ok(true)
}
