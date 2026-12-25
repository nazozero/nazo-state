use super::{Adapter, Args, Change, Engine, Native, ReplySink, invalid, io, resp};
use nazo_state::native::{HyperLogLog, encode_owned_string};
pub(super) fn run<E: Engine>(
    engine: &E,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    sink: &mut ReplySink<'_>,
) -> io::Result<bool> {
    let n = a.len();
    if name == b"PFSELFTEST" {
        if n != 1 {
            resp::wrong_arity(out, name);
        } else {
            HyperLogLog::self_test()?;
            out.extend_from_slice(resp::OK);
        }
        return Ok(true);
    }
    if name == b"PFDEBUG" {
        if n != 3 {
            resp::wrong_arity(out, name);
            return Ok(true);
        }
        if a.at(1).eq_ignore_ascii_case(b"SIMD") {
            let enabled = if a.at(2).eq_ignore_ascii_case(b"ON") {
                HyperLogLog::configure_simd(true)
            } else if a.at(2).eq_ignore_ascii_case(b"OFF") {
                HyperLogLog::configure_simd(false)
            } else {
                resp::error(out, "-ERR Argument must be ON or OFF");
                HyperLogLog::simd_enabled()
            };
            out.extend_from_slice(if enabled {
                b"+enabled\r\n"
            } else {
                b"+disabled\r\n"
            });
            return Ok(true);
        }
        let mut failure = None;
        engine.update(a.at(2), |entry| {
            let Some(entry) = entry else {
                resp::error(out, "-ERR The specified key does not exist");
                return (Change::Keep, ());
            };
            let result = (|| -> io::Result<Change<Vec<u8>>> {
                nazo_state::native::decode_string(entry.value)?;
                let dense = HyperLogLog::dense(entry.value)?;
                if a.at(1).eq_ignore_ascii_case(b"ENCODING") {
                    out.extend_from_slice(if dense { b"+dense\r\n" } else { b"+sparse\r\n" });
                } else if a.at(1).eq_ignore_ascii_case(b"DECODE") {
                    let text = HyperLogLog::sparse_description(entry.value)?;
                    resp::bulk(out, Some(text.as_bytes()));
                } else if a.at(1).eq_ignore_ascii_case(b"GETREG")
                    || a.at(1).eq_ignore_ascii_case(b"TODENSE")
                {
                    let mut sketch = HyperLogLog::decode(Some(entry.value))?;
                    let changed = sketch.make_dense();
                    if a.at(1).eq_ignore_ascii_case(b"GETREG") {
                        out.extend_from_slice(resp::numeric_line(
                            &mut [0; 24],
                            b'*',
                            sketch.registers().len() as i64,
                        ));
                        for &value in sketch.registers() {
                            resp::int(out, i64::from(value));
                        }
                    } else {
                        resp::int(out, i64::from(changed));
                    }
                    if changed {
                        return Ok(Change::Put {
                            value: encode_owned_string(sketch.encoded()),
                            expires_at: entry.expires_at,
                        });
                    }
                } else {
                    resp::error(
                        out,
                        &format!(
                            "-ERR Unknown PFDEBUG subcommand '{}'",
                            String::from_utf8_lossy(a.at(1))
                        ),
                    );
                }
                Ok(Change::Keep)
            })();
            match result {
                Ok(change) => (change, ()),
                Err(error) => {
                    failure = Some(error);
                    (Change::Keep, ())
                }
            }
        })?;
        if let Some(error) = failure {
            return Err(error);
        }
        return Ok(true);
    }
    if !matches!(name, b"PFADD" | b"PFCOUNT" | b"PFMERGE") {
        return Ok(false);
    }
    if n < 2 {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let db = Native::new(Adapter::new(engine));
    if name == b"PFADD" {
        super::scalar_integer(
            sink,
            out,
            db.pfadd(a.at(1), &a.tail(2).collect::<Vec<_>>())? as i64,
        )
    } else if name == b"PFCOUNT" && n == 2 {
        super::scalar_integer(sink, out, db.pfcount(a.at(1))? as i64)
    } else {
        let mut keys: Vec<_> = a.tail(1).collect();
        keys.sort_unstable();
        keys.dedup();
        if keys.len() > nazo_state::MAX_READ_KEYS {
            return Err(invalid("ERR too many keys"));
        }
        // The existing MAX_READ_KEYS bound also bounds script work: each
        // sketch has exactly 16,384 registers regardless of encoded size.
        let merge = |values: &[Option<&[u8]>]| -> io::Result<HyperLogLog> {
            let mut result = HyperLogLog::decode(None)?;
            for value in values {
                result.merge(&HyperLogLog::decode(*value)?)
            }
            Ok(result)
        };
        if name == b"PFCOUNT" {
            let value =
                engine.read_many_dyn(&keys, |values| merge(values).map(|h| h.estimate()))??;
            super::scalar_integer(sink, out, value as i64);
        } else {
            if !engine.atomic_commands() {
                return Err(invalid(
                    "ERR atomic commands unavailable in this persistence mode",
                ));
            }
            engine.commit_commands(&keys, |original| {
                let values: Vec<_> = original.iter().map(|v| v.map(|e| e.value)).collect();
                let h = merge(&values)?;
                let dest = keys.binary_search(&a.at(1)).unwrap();
                let mut edits: Vec<_> = original.iter().map(|_| Change::Keep.into()).collect();
                edits[dest] = Change::Put {
                    value: encode_owned_string(h.encoded()),
                    expires_at: original[dest].and_then(|e| e.expires_at),
                }
                .into();
                Ok((edits, ()))
            })?;
            super::scalar_ok(sink, out);
        }
    }
    Ok(true)
}
