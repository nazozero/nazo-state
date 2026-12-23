use super::{
    Adapter, Aggregate, Args, Engine, Native, NativeBackend, NativeExecution, RespVersion, count,
    int, integer, invalid, io, resp,
};
use nazo_state::native::{SetOperation, combine_set_values, combine_set_values_bounded};

pub(super) fn membership(
    db: &Native<impl NativeBackend>,
    args: Args<'_>,
    out: &mut Vec<u8>,
    exec: &mut NativeExecution<'_>,
    version: RespVersion,
) -> io::Result<()> {
    let answers = db.smismember(args.at(1), &args.tail(2).collect::<Vec<_>>())?;
    if exec.budget.script() {
        let numbers: smallvec::SmallVec<[i64; 8]> = answers.into_iter().map(i64::from).collect();
        super::numeric_slice(&mut exec.sink, out, &numbers, version);
        return Ok(());
    }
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
    mut exec: NativeExecution<'_>,
) -> io::Result<bool> {
    let n = a.len();
    if name == b"SMISMEMBER" {
        if n < 3 {
            resp::wrong_arity(out, name);
            return Ok(true);
        }
        membership(&Native::new(Adapter(engine)), a, out, &mut exec, ver)?;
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
        let db = Native::new(Adapter(engine));
        let moved = if exec.budget.script() {
            db.smove_bounded(
                a.at(1),
                a.at(2),
                a.at(3),
                crate::script_budget::SCRIPT_COLLECTION_WORK,
            )?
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
    let source: Vec<_> = a.tail(first).take(length).collect();
    if store {
        if !engine.atomic_commands() {
            return Err(invalid(
                "ERR atomic commands unavailable in this persistence mode",
            ));
        }
        let db = Native::new(Adapter(engine));
        let length = if exec.budget.script() {
            db.set_store_bounded(
                a.at(1),
                &source,
                operation,
                crate::script_budget::SCRIPT_COLLECTION_WORK,
            )?
        } else {
            db.set_store(a.at(1), &source, operation)?
        };
        super::scalar_integer(&mut exec.sink, out, length as i64);
    } else {
        if !exec.budget.script()
            && matches!(operation, SetOperation::Intersection)
            && let Some(backend) = engine.set_backend()
        {
            let mut output = None;
            let mut target = Some(&mut *out);
            let marker = if ver == RespVersion::Resp3 {
                b'~'
            } else {
                b'*'
            };
            if let Some(n) = backend.intersection(&source, &mut |x| {
                if !cardinal {
                    output
                        .get_or_insert_with(|| Aggregate::new(target.take().unwrap(), marker))
                        .bytes(x)?;
                }
                Ok(())
            })? {
                if cardinal {
                    int(out, if limit == 0 { n } else { limit.min(n) } as i64);
                } else if let Some(output) = output {
                    output.finish(n)?;
                } else {
                    count(out, marker, 0);
                }
                return Ok(true);
            }
        }
        engine.read_many_dyn(&source, |values| -> io::Result<()> {
            let now = Adapter(engine).native_time_millis();
            let result = if exec.budget.script() {
                combine_set_values_bounded(
                    values,
                    operation,
                    now,
                    crate::script_budget::SCRIPT_COLLECTION_WORK,
                )?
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
                if exec.budget.script() {
                    if result.len() >= crate::script_budget::SCRIPT_ITEMS {
                        return Err(invalid("ERR script command reply exceeds budget"));
                    }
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
