//! The async Dart callback runs without a guard. Validate its read set and
//! publish its last write per key under the existing indexed transaction.

use nazo_state::{
    Change,
    native::{NativeBackend, decode_string, encode_string},
};
use std::{io, time::Duration};

// Each key has one edit. Bits 0..1 select any / absent / exact bytes,
// bits 2..3 select keep / put / delete, followed by an optional u32 TTL.
pub(super) fn commit(backend: &impl NativeBackend, args: &[&[u8]]) -> io::Result<bool> {
    let invalid = |message: &'static str| io::Error::new(io::ErrorKind::InvalidInput, message);
    let (ops, tail) = args.as_chunks::<4>();
    if !tail.is_empty() || ops.is_empty() {
        return Err(invalid(
            "expected key, flags, expected value and replacement",
        ));
    }
    let keys: Vec<_> = ops.iter().map(|op| op[0]).collect();
    backend.native_indexed_transaction(&keys, |rows| {
        let mut edits = Vec::with_capacity(rows.len());
        for ([_, flags, expected, value], row) in ops.iter().zip(rows) {
            let (&flags, ttl) = flags
                .split_first()
                .ok_or_else(|| invalid("missing flags"))?;
            let matches = match flags & 3 {
                0 => true,
                1 => row.is_none(),
                2 => row.as_ref().and_then(|v| decode_string(v.value).ok()) == Some(*expected),
                _ => return Err(invalid("invalid precondition")),
            };
            if !matches {
                return Ok((rows.iter().map(|_| Change::Keep.into()).collect(), false));
            }
            let change = match flags >> 2 {
                0 if ttl.is_empty() => Change::Keep,
                1 => {
                    let expires_at = if ttl.is_empty() {
                        None
                    } else {
                        let ms =
                            u32::from_le_bytes(ttl.try_into().map_err(|_| invalid("invalid TTL"))?);
                        if ms == 0 {
                            return Err(invalid("invalid TTL"));
                        }
                        Some(backend.native_time_instant() + Duration::from_millis(ms.into()))
                    };
                    Change::Put {
                        value: encode_string(value).into_owned(),
                        expires_at,
                    }
                }
                2 if ttl.is_empty() && row.is_some() => Change::Delete,
                2 if ttl.is_empty() => Change::Keep,
                _ => return Err(invalid("invalid transaction edit")),
            };
            edits.push(change.into());
        }
        Ok((edits, true))
    })
}
