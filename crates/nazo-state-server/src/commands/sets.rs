use super::{
    Adapter, Aggregate, Args, Engine, Native, NativeBackend, NativeExecution, RespVersion, count,
    int, integer, invalid, io, resp,
};
use nazo_state::native::{SetOperation, combine_set_values, combine_set_values_bounded};

pub(super) fn membership(
    db: &Native<impl NativeBackend>,
    args: Args<'_>,
    out: &mut Vec<u8>,
    exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
    version: RespVersion,
) -> io::Result<()> {
    let answers = db.smismember(args.at(1), &args.tail(2).collect::<Vec<_>>())?;
    #[cfg(feature = "lua")]
    if exec.sink.is_some() {
        let numbers: smallvec::SmallVec<[i64; 8]> = answers.into_iter().map(i64::from).collect();
        super::numeric_slice(&mut exec.sink, out, &numbers, version);
        return Ok(());
    }
    let _ = (exec, version);
    count(out, b'*', answers.len());
    for answer in answers {
        int(out, answer as i64);
    }
    Ok(())
}

pub(super) fn run<E: Engine>(
    engine: &E,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    ver: RespVersion,
    mut exec: NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    let n = a.len();
    if name == b"SMISMEMBER" {
        if n < 3 {
            resp::wrong_arity(out, name);
            return Ok(true);
        }
        membership(&Native::new(Adapter::new(engine)), a, out, &mut exec, ver)?;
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
        let db = Native::new(Adapter::new(engine));
        let moved = if let Some(max_work) = exec.budget.collection_work() {
            db.smove_bounded(a.at(1), a.at(2), a.at(3), max_work)?
        } else {
            db.smove(a.at(1), a.at(2), a.at(3))?
        };
        super::scalar_integer(&mut exec.sink, out, moved as i64);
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
            integer::<usize>(a.at(c + 3)).map_err(|_| invalid("ERR LIMIT can't be negative"))?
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
        let db = Native::new(Adapter::new(engine));
        let length = if let Some(max_work) = exec.budget.collection_work() {
            db.set_store_bounded(a.at(1), &source, operation, max_work)?
        } else {
            db.set_store(a.at(1), &source, operation)?
        };
        super::scalar_integer(&mut exec.sink, out, length as i64);
    } else {
        if exec.budget.collection_work().is_none()
            && exec.sink.is_none()
            && matches!(operation, SetOperation::Intersection)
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
            let now = Adapter::new(engine).native_time_millis();
            let result = if let Some(max_work) = exec.budget.collection_work() {
                combine_set_values_bounded(values, operation, now, max_work)?
            } else {
                combine_set_values(values, operation, now)?
            };
            if cardinal {
                super::scalar_integer(
                    &mut exec.sink,
                    out,
                    if limit == 0 {
                        result.len()
                    } else {
                        limit.min(result.len())
                    } as i64,
                )
            } else {
                if exec
                    .budget
                    .reply_items()
                    .is_some_and(|max| result.len() > max)
                {
                    return Err(invalid("ERR command reply exceeds budget"));
                }
                #[cfg(feature = "lua")]
                if exec.sink.is_some() {
                    let values: smallvec::SmallVec<[Option<&[u8]>; 8]> =
                        result.keys().map(|member| Some(*member)).collect();
                    return super::projected_items(&mut exec, out, &values, ver, true);
                }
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
