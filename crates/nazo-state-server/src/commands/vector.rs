use super::{bulk, count, float, int, integer, invalid};
use crate::{resp::Args, resp_codec::RespVersion};
use nazo_state::native::{MAX_VECTOR_DIMENSIONS, Native, NativeBackend};
use std::io;

fn input(a: Args<'_>) -> io::Result<(Vec<f32>, usize)> {
    if a.at(2).eq_ignore_ascii_case(b"FP32") {
        let raw = a.at(3);
        if raw.is_empty() || !raw.len().is_multiple_of(4) || raw.len() / 4 > MAX_VECTOR_DIMENSIONS {
            return Err(invalid("invalid FP32 vector length"));
        }
        return Ok((
            raw.as_chunks::<4>()
                .0
                .iter()
                .map(|&v| f32::from_le_bytes(v))
                .collect(),
            4,
        ));
    }
    if !a.at(2).eq_ignore_ascii_case(b"VALUES") {
        return Err(invalid("expected FP32 or VALUES"));
    }
    let dimensions: usize = integer(a.at(3))?;
    if dimensions == 0 || dimensions > MAX_VECTOR_DIMENSIONS || dimensions > a.len() - 4 {
        return Err(invalid("invalid vector dimensionality"));
    }
    let values = (4..4 + dimensions)
        .map(|i| {
            std::str::from_utf8(a.at(i))
                .ok()
                .and_then(|v| v.parse::<f32>().ok())
                .ok_or_else(|| invalid("invalid vector component"))
        })
        .collect::<io::Result<Vec<_>>>()?;
    Ok((values, 4 + dimensions))
}

fn boolean(out: &mut Vec<u8>, result: bool, version: RespVersion) {
    if version == RespVersion::Resp3 {
        out.extend_from_slice(if result { b"#t\r\n" } else { b"#f\r\n" });
    } else {
        int(out, i64::from(result));
    }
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
        b"VCARD" if n == 2 => int(out, db.vcard(a.at(1))? as i64),
        b"VDIM" if n == 2 => match db.vdim(a.at(1))? {
            0 => return Err(invalid("ERR key does not exist")),
            dimensions => int(out, dimensions as i64),
        },
        b"VREM" if n == 3 => boolean(out, db.vrem(a.at(1), a.at(2))?, v),
        b"VADD" if n >= 5 => {
            let (vector, pos) = input(a)?;
            if !(pos + 1 == n || pos + 2 == n && a.at(pos + 1).eq_ignore_ascii_case(b"NOQUANT")) {
                return Err(invalid("expected member and optional NOQUANT"));
            }
            boolean(out, db.vadd(a.at(1), a.at(pos), &vector)?, v);
        }
        b"VSIM" if n >= 4 => {
            let (vector, mut pos) = input(a)?;
            let (mut limit, mut scores, mut truth) = (None, false, false);
            while pos < n {
                let arg = a.at(pos);
                if arg.eq_ignore_ascii_case(b"WITHSCORES") && !scores {
                    scores = true;
                } else if arg.eq_ignore_ascii_case(b"COUNT") && limit.is_none() && pos + 1 < n {
                    pos += 1;
                    limit = Some(integer(a.at(pos))?);
                } else if arg.eq_ignore_ascii_case(b"TRUTH") && !truth {
                    truth = true;
                } else {
                    return Err(invalid("unsupported VSIM option"));
                }
                pos += 1;
            }
            let results = db.vsim(a.at(1), &vector, limit.unwrap_or(10))?;
            let map = scores && v == RespVersion::Resp3 && !results.is_empty();
            count(
                out,
                if map { b'%' } else { b'*' },
                results.len() * if scores && !map { 2 } else { 1 },
            );
            for (name, score) in results {
                bulk(out, Some(&name));
                if scores {
                    float(out, score, v);
                }
            }
        }
        _ => return Err(invalid("wrong number of arguments")),
    }
    Ok(())
}
