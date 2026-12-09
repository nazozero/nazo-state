use super::*;
use crate::{pipeline::Staged, transaction::AtomicRows};
use nazo_state::native::{encode_set, set_members};
use std::collections::BTreeSet;

fn combine<'a>(values: &[Option<&'a [u8]>], operation: &[u8]) -> io::Result<BTreeSet<&'a [u8]>> {
    let mut result = BTreeSet::new();
    for (i, value) in values.iter().enumerate() {
        let current = set_members(*value)?;
        if i == 0 || operation == b"SUNION" {
            result.extend(current)
        } else if operation == b"SINTER" {
            result.retain(|member| current.contains(member))
        } else {
            result.retain(|member| !current.contains(member))
        }
    }
    Ok(result)
}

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
        if !E::ATOMIC_COMMANDS {
            return Err(invalid(
                "ERR atomic commands unavailable in this persistence mode",
            ));
        }
        let mut keys = vec![a.at(1), a.at(2)];
        keys.sort_unstable();
        keys.dedup();
        let moved = engine.commit_commands(&keys, |original| {
            let mut rows = AtomicRows::new(original, engine.command_time());
            let staged = Staged::new(&keys, &mut rows);
            let store = Native::new(Adapter(&staged));
            let moved = store.sismember(a.at(1), a.at(3))?;
            if moved && a.at(1) != a.at(2) {
                store.sadd(a.at(2), &[a.at(3)])?;
                store.srem(a.at(1), &[a.at(3)])?;
            }
            Ok((rows.changes, moved))
        })?;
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
        if !E::ATOMIC_COMMANDS {
            return Err(invalid(
                "ERR atomic commands unavailable in this persistence mode",
            ));
        }
        let mut keys = source.clone();
        keys.push(a.at(1));
        keys.sort_unstable();
        keys.dedup();
        let length = engine.commit_commands(&keys, |original| {
            let inputs: Vec<_> = source
                .iter()
                .map(|k| original[keys.binary_search(k).unwrap()].map(|e| e.value))
                .collect();
            let result = combine(&inputs, operation)?;
            let length = result.len();
            let mut edits: Vec<_> = original.iter().map(|_| Change::Keep.into()).collect();
            edits[keys.binary_search(&a.at(1)).unwrap()] = encode_set(&result)?.into();
            Ok((edits, length))
        })?;
        int(out, length as i64);
    } else {
        engine.read_many_dyn(&source, |values| -> io::Result<()> {
            let result = combine(values, operation)?;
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
                for member in &result {
                    aggregate.bytes(member)?
                }
                aggregate.finish(result.len())?;
            }
            Ok(())
        })??;
    }
    Ok(true)
}
