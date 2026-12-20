mod digest;
use super::{Adapter, Args, Native, RespVersion, bulk, count, int, integer, invalid, resp};
use crate::engine::Engine;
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
fn flag(out: &mut Vec<u8>, value: bool, v: RespVersion) {
    if v == RespVersion::Resp3 {
        out.extend_from_slice(if value { b"#t\r\n" } else { b"#f\r\n" });
    } else {
        int(out, i64::from(value));
    }
}
fn decimal(out: &mut Vec<u8>, n: f64, v: RespVersion) {
    let text = super::module_number::number_text(if n == 0. { 0. } else { n }, RespVersion::Resp3);
    if v == RespVersion::Resp3 {
        out.push(b',');
        out.extend_from_slice(text.as_bytes());
        out.extend_from_slice(b"\r\n");
    } else {
        bulk(out, Some(text.as_bytes()));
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
fn bools(out: &mut Vec<u8>, results: Vec<io::Result<bool>>, multi: bool, ver: RespVersion) {
    if multi {
        count(out, b'*', results.len());
    }
    for result in results {
        match result {
            Ok(v) => flag(out, v, ver),
            Err(e) => module_error(out, &e),
        }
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
) -> io::Result<bool> {
    let begin = out.len();
    match execute_inner(engine, verb, a, out, v) {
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
        return digest::execute(engine, verb, a, out, v);
    }
    if verb.starts_with(b"TOPK.") {
        return topk(engine, verb, a, out, v, seeded);
    }
    if verb.starts_with(b"CMS.") {
        return count_min(engine, verb, a, out, v);
    }
    if matches!(
        verb,
        b"BF.SCANDUMP" | b"CF.SCANDUMP" | b"BF.LOADCHUNK" | b"CF.LOADCHUNK"
    ) {
        return filter_dump(engine, verb, a, out, v);
    }
    if verb.starts_with(b"BF.") {
        return bloom(engine, verb, a, out, v);
    }
    if verb.starts_with(b"CF.") {
        return cuckoo(engine, verb, a, out, v);
    }
    resp::wrong_arity(out, a.at(0));
    Ok(true)
}

fn filter_dump<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
) -> io::Result<bool> {
    let n = a.len();
    let db = Native::new(Adapter(engine));
    let key = a.at(1);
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
            db.sketch_read(key, kind, |s| {
                let value = s.ok_or_else(missing)?;
                let (next, data) = match &value {
                    Sketch::Bloom(b) => {
                        let (n, data) = b.dump(cursor);
                        (n, Some(data))
                    }
                    Sketch::Cuckoo(c) => c.dump(cursor)?,
                    _ => unreachable!(),
                };
                count(out, b'*', 2);
                int(out, next);
                if let Some(bytes) = data {
                    bulk(out, Some(&bytes));
                } else {
                    out.extend_from_slice(resp::nil(v));
                }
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
                    Sketch::Bloom(Bloom::from_dump(a.at(3))?)
                } else {
                    Sketch::Cuckoo(Cuckoo::from_dump(a.at(3))?)
                };
                db.sketch_create(key, sketch)?;
            } else {
                db.sketch_update(
                    key,
                    kind,
                    || Err(missing()),
                    |s| match s {
                        Sketch::Bloom(b) => b.load_chunk(cursor, a.at(3)),
                        Sketch::Cuckoo(c) => c.load_chunk(cursor, a.at(3)),
                        _ => unreachable!(),
                    },
                )?;
            }
            out.extend_from_slice(resp::OK);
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
fn apply_topk(
    t: &mut TopK<'_>,
    a: Args<'_>,
    first: usize,
    update: TopKUpdate,
    seed: u64,
) -> Vec<TopKReply> {
    t.set_seed(seed);
    let mut rows = Vec::new();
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
        rows.push(Ok(t.add(a.at(i), amount)));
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
fn topk<E: Engine>(
    engine: &E,
    verb: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    v: RespVersion,
    seeded: bool,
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
            db.sketch_create(key, Sketch::TopK(TopK::new(k, width, depth, decay)?))
                .map_err(|e| exists_error(e, "TopK: key already exists"))?;
            out.extend_from_slice(resp::OK);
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
            let rows = db.sketch_update(
                key,
                b'K',
                || Err(invalid("TopK: key does not exist")),
                |s| {
                    let Sketch::TopK(t) = s else { unreachable!() };
                    Ok(apply_topk(t, a, first, update, seed))
                },
            )?;
            #[cfg(feature = "replication")]
            if engine.replication_active() {
                replicate_topk_prefix(a, first, update, seed, &rows);
            }
            count(out, b'*', rows.len());
            for row in rows {
                match row {
                    Ok(Some(item)) => {
                        bulk(
                            out,
                            Some(item.split(|b| *b == 0).next().unwrap_or_default()),
                        );
                    }
                    Ok(None) => out.extend_from_slice(resp::nil(v)),
                    Err(e) => module_error(out, &e),
                }
            }
        }
        b"TOPK.QUERY" | b"TOPK.COUNT" if n >= 3 => db.sketch_read(key, b'K', |s| {
            let Some(Sketch::TopK(t)) = s else {
                return Err(invalid("TopK: key does not exist"));
            };
            count(out, b'*', n - 2);
            for item in a.tail(2) {
                if verb == b"TOPK.QUERY" {
                    flag(out, t.contains(item), v);
                } else {
                    int(out, i64::from(t.count(item)));
                }
            }
            Ok(())
        })?,
        b"TOPK.LIST" if n == 2 || n == 3 => db.sketch_read(key, b'K', |s| {
            if n == 3 && !is(a.at(2), b"WITHCOUNT") {
                return Err(invalid("WITHCOUNT keyword expected"));
            }
            let Some(Sketch::TopK(t)) = s else {
                return Err(invalid("TopK: key does not exist"));
            };
            let rows = t.list();
            count(out, b'*', rows.len() * if n == 3 { 2 } else { 1 });
            for (item, amount) in rows {
                bulk(
                    out,
                    Some(item.split(|b| *b == 0).next().unwrap_or_default()),
                );
                if n == 3 {
                    int(out, i64::from(amount));
                }
            }
            Ok(())
        })?,
        b"TOPK.INFO" if n == 2 => db.sketch_read(key, b'K', |s| {
            let Some(Sketch::TopK(t)) = s else {
                return Err(invalid("TopK: key does not exist"));
            };
            header(out, 4, v);
            for (name, amount) in [("k", t.k), ("width", t.width), ("depth", t.depth)] {
                field(out, name);
                int(out, i64::from(amount));
            }
            field(out, "decay");
            decimal(out, t.decay, v);
            Ok(())
        })?,
        _ => {
            resp::wrong_arity(out, a.at(0));
        }
    }
    Ok(true)
}

fn bloom_reserve(a: Args<'_>) -> io::Result<Bloom<'static>> {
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
    Bloom::new(capacity, error, expansion, scalable)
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
) -> io::Result<bool> {
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = a.at(1);
    match verb {
        b"BF.RESERVE" if n >= 4 => {
            db.sketch_create(key, Sketch::Bloom(bloom_reserve(a)?))?;
            out.extend_from_slice(resp::OK);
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
            let values = db.sketch_update(
                key,
                b'B',
                || {
                    if nocreate {
                        Err(missing())
                    } else {
                        Ok(Sketch::Bloom(Bloom::new(
                            capacity, error, expansion, scalable,
                        )?))
                    }
                },
                |sketch| {
                    let Sketch::Bloom(filter) = sketch else {
                        unreachable!()
                    };
                    let mut values = Vec::new();
                    for item in a.tail(from) {
                        let status = filter.add(item);
                        let failed = status.is_err();
                        values.push(status);
                        if failed {
                            break;
                        }
                    }
                    Ok(values)
                },
            )?;
            bools(out, values, verb != b"BF.ADD", v);
        }
        b"BF.EXISTS" | b"BF.MEXISTS" if n >= 3 => {
            if verb == b"BF.EXISTS" && n != 3 {
                resp::wrong_arity(out, a.at(0));
                return Ok(true);
            }
            let multi = verb == b"BF.MEXISTS";
            let result = db.sketch_read(key, b'B', |sketch| {
                let filter = sketch.map(|s| {
                    let Sketch::Bloom(b) = s else { unreachable!() };
                    b
                });
                let values = a
                    .tail(2)
                    .map(|item| Ok(filter.as_ref().is_some_and(|f| f.contains(item))))
                    .collect();
                bools(out, values, multi, v);
                Ok(())
            });
            if result
                .as_ref()
                .is_err_and(|e| SketchError::WrongType.matches(e))
            {
                bools(out, a.tail(2).map(|_| Ok(false)).collect(), multi, v);
            } else {
                result?;
            }
        }
        b"BF.CARD" if n == 2 => db.sketch_read(key, b'B', |s| {
            let val = match s {
                Some(Sketch::Bloom(b)) => b.info().items,
                _ => 0,
            };
            int(out, val as i64);
            Ok(())
        })?,
        b"BF.DEBUG" if n == 2 => db.sketch_read(key, b'B', |s| {
            let Some(Sketch::Bloom(filter)) = s else {
                return Err(missing());
            };
            let rows = filter.debug();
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
            let selected: Vec<_> = fields
                .iter()
                .filter(|p| n == 2 || is(a.at(2), p.0.as_bytes()))
                .collect();
            if selected.is_empty() {
                return Err(invalid("ERR Invalid information value"));
            }
            if n == 2 || v == RespVersion::Resp3 {
                header(out, selected.len(), v);
            } else {
                count(out, b'*', 1);
            }
            for (_, name, val) in selected {
                if n == 2 || v == RespVersion::Resp3 {
                    field(out, name);
                }
                if let Some(value) = val {
                    int(out, *value as i64);
                } else {
                    out.extend_from_slice(resp::nil(v));
                }
            }
            Ok(())
        })?,
        _ => {
            resp::wrong_arity(out, a.at(0));
        }
    }
    Ok(true)
}

fn cuckoo_reserve(a: Args<'_>) -> io::Result<Cuckoo<'static>> {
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
    Cuckoo::new(capacity, bucket, iterations, expansion)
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
) -> io::Result<bool> {
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = a.at(1);
    match verb {
        b"CF.DEBUG" if n == 2 => db.sketch_read(key, b'C', |s| {
            let Some(Sketch::Cuckoo(c)) = s else {
                return Err(missing());
            };
            bulk(out, Some(c.debug().as_bytes()));
            Ok(())
        })?,
        b"CF.RESERVE" if n >= 3 => {
            db.sketch_create(key, Sketch::Cuckoo(cuckoo_reserve(a)?))?;
            out.extend_from_slice(resp::OK);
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
            let result = db.sketch_update(
                key,
                b'C',
                || {
                    if nocreate {
                        Err(missing())
                    } else {
                        Ok(Sketch::Cuckoo(Cuckoo::new(capacity, 2, 20, 1)?))
                    }
                },
                |s| {
                    let Sketch::Cuckoo(filter) = s else {
                        unreachable!()
                    };
                    Ok(a.tail(from)
                        .map(|item| filter.add(item, unique))
                        .collect::<Vec<_>>())
                },
            )?;
            if insert {
                count(out, b'*', result.len());
                for item in result {
                    match item {
                        Ok(value) => {
                            if unique || v == RespVersion::Resp2 {
                                int(out, i64::from(value));
                            } else {
                                flag(out, value, v);
                            }
                        }
                        Err(e) if SketchError::Full.matches(&e) => {
                            if unique || v == RespVersion::Resp2 {
                                int(out, -1);
                            } else {
                                flag(out, false, v);
                            }
                        }
                        Err(e) => module_error(out, &e),
                    }
                }
            } else {
                bools(out, result, false, v);
            }
        }
        b"CF.EXISTS" | b"CF.MEXISTS" | b"CF.COUNT" if n >= 3 => {
            let result = db.sketch_read(key, b'C', |s| {
                let filter = s.map(|s| {
                    let Sketch::Cuckoo(b) = s else { unreachable!() };
                    b
                });
                if verb == b"CF.MEXISTS" {
                    count(out, b'*', n - 2);
                } else if n != 3 {
                    resp::wrong_arity(out, a.at(0));
                    return Ok(());
                }
                for item in a.tail(2) {
                    let val = filter.as_ref().map_or(0, |b| b.count(item));
                    if verb == b"CF.COUNT" {
                        int(out, val as i64);
                    } else {
                        flag(out, val != 0, v);
                    }
                }
                Ok(())
            });
            if result
                .as_ref()
                .is_err_and(|e| SketchError::WrongType.matches(e))
            {
                if verb == b"CF.MEXISTS" {
                    count(out, b'*', n - 2);
                }
                for _ in a.tail(2) {
                    if verb == b"CF.COUNT" {
                        int(out, 0);
                    } else {
                        flag(out, false, v);
                    }
                }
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
                    Ok(b.delete(a.at(2)))
                },
            )?;
            flag(out, result, v);
        }
        b"CF.COMPACT" if n == 2 => {
            db.sketch_update(
                key,
                b'C',
                || Err(invalid("Cuckoo filter was not found")),
                |s| {
                    let Sketch::Cuckoo(b) = s else { unreachable!() };
                    b.compact(true);
                    Ok(())
                },
            )
            .map_err(|e| {
                if SketchError::WrongType.matches(&e) {
                    invalid("Cuckoo filter was not found")
                } else {
                    e
                }
            })?;
            out.extend_from_slice(resp::OK);
        }
        b"CF.INFO" if n == 2 => db.sketch_read(key, b'C', |s| {
            let Some(Sketch::Cuckoo(b)) = s else {
                return Err(missing());
            };
            let info = b.info();
            header(out, 8, v);
            for (name, val) in [
                ("Size", info.bytes as u64),
                ("Number of buckets", info.buckets),
                ("Number of filters", info.filters as u64),
                ("Number of items inserted", b.items),
                ("Number of items deleted", b.deleted),
                ("Bucket size", u64::from(b.bucket_size)),
                ("Expansion rate", u64::from(b.expansion)),
                ("Max iterations", u64::from(b.iterations)),
            ] {
                field(out, name);
                int(out, val as i64);
            }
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
) -> io::Result<bool> {
    let db = Native::new(Adapter(engine));
    let n = a.len();
    let key = a.at(1);
    match verb {
        b"CMS.INITBYDIM" | b"CMS.INITBYPROB" if n == 4 || n == 6 => {
            let (width, depth, cell) = cms_dimensions(a, verb)?;
            db.sketch_create(key, Sketch::CountMin(CountMin::new(width, depth, cell)?))
                .map_err(|e| exists_error(e, "CMS: key already exists"))?;
            out.extend_from_slice(resp::OK);
        }
        b"CMS.QUERY" if n >= 3 => db.sketch_read(key, b'M', |s| {
            let Some(Sketch::CountMin(c)) = s else {
                return Err(invalid("CMS: key does not exist"));
            };
            count(out, b'*', n - 2);
            for item in a.tail(2) {
                int(out, c.query(item) as i64);
            }
            Ok(())
        })?,
        b"CMS.INCRBY" if n >= 4 && n.is_multiple_of(2) => {
            let increments = (2..n)
                .step_by(2)
                .map(|i| {
                    integer(a.at(i + 1))
                        .map(|amount| (a.at(i), amount))
                        .map_err(|_| invalid("CMS: Cannot parse number"))
                })
                .collect::<io::Result<Vec<_>>>()?;
            let results = db.sketch_update(
                key,
                b'M',
                || Err(invalid("CMS: key does not exist")),
                |s| {
                    let Sketch::CountMin(c) = s else {
                        unreachable!()
                    };
                    Ok(increments
                        .into_iter()
                        .map(|(item, n)| c.increment(item, n))
                        .collect::<Vec<_>>())
                },
            )?;
            count(out, b'*', results.len());
            for result in results {
                match result {
                    Ok(n) => int(out, n as i64),
                    Err(e) => module_error(out, &e),
                }
            }
        }
        b"CMS.INFO" if n == 2 => db.sketch_read(key, b'M', |s| {
            let Some(Sketch::CountMin(c)) = s else {
                return Err(invalid("CMS: key does not exist"));
            };
            header(out, 4, v);
            for (key, n) in [
                ("width", u64::from(c.width)),
                ("depth", u64::from(c.depth)),
                ("count", c.count),
                ("cell_size", u64::from(c.cell_size)),
            ] {
                field(out, key);
                int(out, n as i64);
            }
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
            db.cms_merge(key, &sources)?;
            out.extend_from_slice(resp::OK);
        }
        _ => {
            resp::wrong_arity(out, a.at(0));
        }
    }
    Ok(true)
}
