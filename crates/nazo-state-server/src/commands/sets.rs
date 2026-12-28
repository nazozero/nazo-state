use super::{
    Adapter, Aggregate, Args, Engine, Native, NativeBackend, RespVersion, count, int, integer,
    invalid, io, resp,
};
use nazo_state::native::{SetOperation, combine_set_values};

pub(super) fn run<E: Engine>(
    engine: &E,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
) -> io::Result<bool> {
    let n = a.len();
    if name == b"SMISMEMBER" {
        if n < 3 {
            resp::wrong_arity(out, name);
            return Ok(true);
        }
        let answers =
            Native::new(Adapter(engine)).smismember(a.at(1), &a.tail(2).collect::<Vec<_>>())?;
        count(out, b'*', answers.len());
        for answer in answers {
            int(out, answer as i64)
        }
        return Ok(true);
    }
    if name == b"SMOVE" {
        if n != 4 {
            resp::wrong_arity(out, name);
            return Ok(true);
        }
        if !engine.atomic_commands() {
            return Err(invalid(
                "ERR atomic commands unavailable in this persistence mode",
            ));
        }
        let moved = Native::new(Adapter(engine)).smove(a.at(1), a.at(2), a.at(3))?;
        int(out, moved as i64);
        return Ok(true);
    }
    let store = matches!(name, b"SUNIONSTORE" | b"SINTERSTORE" | b"SDIFFSTORE");
    let cardinal = matches!(name, b"SINTERCARD" | b"SUNIONCARD" | b"SDIFFCARD");
    let operation = if store {
        &name[..name.len() - 5]
    } else if cardinal {
        &name[..name.len() - 4]
    } else {
        name
    };
    if !matches!(operation, b"SUNION" | b"SINTER" | b"SDIFF") {
        return Ok(false);
    }
    let operation = match operation {
        b"SUNION" => SetOperation::Union,
        b"SINTER" => SetOperation::Intersection,
        _ => SetOperation::Difference,
    };
    if n < if store || cardinal { 3 } else { 2 } {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let (first, length, limit) = if cardinal {
        let c = integer::<usize>(a.at(1))
            .map_err(|_| invalid("ERR numkeys should be greater than 0"))?;
        if c == 0 {
            return Err(invalid("ERR numkeys should be greater than 0"));
        }
        if c > n - 2 {
            return Err(invalid(
                "ERR Number of keys can't be greater than number of args",
            ));
        }
        let limit = if c + 2 == n {
            0
        } else if c + 4 == n && a.at(c + 2).eq_ignore_ascii_case(b"LIMIT") {
            super::parse_limit(a.at(c + 3)).map_err(|_| invalid("ERR LIMIT can't be negative"))?
        } else {
            return Err(invalid("ERR syntax error"));
        };
        (2, c, limit)
    } else {
        let first = if store { 2 } else { 1 };
        (first, n - first, 0)
    };
    let mut source: smallvec::SmallVec<[&[u8]; 8]> = smallvec::SmallVec::with_capacity(length);
    source.extend(a.tail(first).take(length));
    if store {
        if !engine.atomic_commands() {
            return Err(invalid(
                "ERR atomic commands unavailable in this persistence mode",
            ));
        }
        let length = Native::new(Adapter(engine)).set_store(a.at(1), &source, operation)?;
        int(out, length as i64);
    } else {
        if matches!(operation, SetOperation::Intersection)
            && let Some(backend) = engine.set_backend()
        {
            if cardinal {
                if let Some(n) = backend.intersection(&source, limit, None)? {
                    int(out, if limit == 0 { n } else { limit.min(n) } as i64);
                    return Ok(true);
                }
            } else {
                let mut output = None;
                let mut target = Some(&mut *out);
                let marker = if ver == RespVersion::Resp3 {
                    b'~'
                } else {
                    b'*'
                };
                let mut emit = |x: &[u8]| {
                    output
                        .get_or_insert_with(|| Aggregate::new(target.take().unwrap(), marker))
                        .bytes(x)
                };
                if let Some(n) = backend.intersection(&source, 0, Some(&mut emit))? {
                    if let Some(output) = output {
                        output.finish(n)?;
                    } else {
                        count(out, marker, 0);
                    }
                    return Ok(true);
                }
            }
        }
        engine.read_many_dyn(&source, |values| -> io::Result<()> {
            let result =
                combine_set_values(values, operation, Adapter(engine).native_time_millis())?;
            if cardinal {
                int(
                    out,
                    if limit == 0 {
                        result.len()
                    } else {
                        limit.min(result.len())
                    } as i64,
                )
            } else {
                let mut aggregate = Aggregate::new(
                    out,
                    if ver == RespVersion::Resp3 {
                        b'~'
                    } else {
                        b'*'
                    },
                );
                for member in result.keys() {
                    aggregate.bytes(member)?
                }
                aggregate.finish(result.len())?;
            }
            Ok(())
        })??;
    }
    Ok(true)
}
