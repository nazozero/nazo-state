use super::*;
use nazo_state::native::{HyperLogLog, encode_owned_string};
pub(super) fn run<E: Engine>(
    engine: &E,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
) -> io::Result<bool> {
    let n = a.len();
    if !matches!(name, b"PFADD" | b"PFCOUNT" | b"PFMERGE") {
        return Ok(false);
    }
    if n < 2 {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let db = Native::new(Adapter(engine));
    if name == b"PFADD" {
        int(
            out,
            db.pfadd(a.at(1), &a.tail(2).collect::<Vec<_>>())? as i64,
        )
    } else if name == b"PFCOUNT" && n == 2 {
        int(out, db.pfcount(a.at(1))? as i64)
    } else {
        let mut keys: Vec<_> = a.tail(1).collect();
        keys.sort_unstable();
        keys.dedup();
        if keys.len() > nazo_state::MAX_READ_KEYS {
            return Err(invalid("ERR too many keys"));
        }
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
            int(out, value as i64);
        } else {
            if !E::ATOMIC_COMMANDS {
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
            out.extend_from_slice(resp::OK);
        }
    }
    Ok(true)
}
