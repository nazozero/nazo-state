//! Atomic string writes with key-count, existence and expiration options.
use super::{Args, Engine, SetOptions, expiry_error, is, number};
use crate::resp::{self, error, int};
use nazo_state::{Change, native::encode_string};
use std::io;

#[inline]
pub(super) fn has_pairs(argc: usize) -> bool {
    argc >= 3 && !argc.is_multiple_of(2)
}

pub(crate) fn count(a: Args<'_>) -> Result<usize, &'static str> {
    let n = number(a.at(1)).map_err(|_| "-ERR invalid numkeys value")?;
    if !(1..=i64::from(i32::MAX)).contains(&n) {
        return Err("-ERR invalid numkeys value");
    }
    let n = n as usize;
    if n > (a.len() - 2) / 2 {
        return Err("-ERR wrong number of key-value pairs");
    }
    Ok(n)
}

pub(super) fn execute<E: Engine>(db: &E, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
    let extended = is(a.at(0), b"MSETEX");
    let valid = if extended {
        a.len() >= 4
    } else {
        has_pairs(a.len())
    };
    if !valid {
        resp::wrong_arity(out, a.at(0));
        return Ok(());
    }
    let (start, n) = if extended {
        match count(a) {
            Ok(n) => (2, n),
            Err(e) => {
                error(out, e);
                return Ok(());
            }
        }
    } else {
        (1, (a.len() - 1) / 2)
    };
    let mut opt = SetOptions {
        nx: !extended,
        ..Default::default()
    };
    if extended && let Err(e) = opt.parse_tail::<false>(db, a.tail(start + 2 * n)) {
        expiry_error(out, e, a.at(0));
        return Ok(());
    }
    let mut keys: Vec<_> = a.tail(start).step_by(2).take(n).collect();
    keys.sort_unstable();
    keys.dedup();
    if !db.atomic_commands() {
        error(
            out,
            "-ERR atomic write exceeds limits for this storage mode",
        );
        return Ok(());
    }
    // Reject on one atomic index snapshot. A candidate write still checks
    // the condition under its writer guard in case another command won.
    #[cfg(feature = "disk")]
    if E::DISK && opt.nx && db.count_existing(&keys)? != 0 {
        int(out, 0);
        return Ok(());
    }
    let mut values = vec![b"".as_slice(); keys.len()];
    for i in 0..n {
        let p = start + i * 2;
        values[keys.binary_search(&a.at(p)).unwrap()] = a.at(p + 1)
    }
    let accepted = db.indexed_commit(&keys, |original| {
        if original
            .iter()
            .any(|v| opt.nx && v.is_some() || opt.xx && v.is_none())
        {
            return Ok((
                original.iter().map(|_| Change::Keep.into()).collect(),
                false,
            ));
        }
        let edits = values
            .iter()
            .zip(original)
            .map(|(v, old)| {
                if opt.due {
                    Change::Delete
                } else {
                    Change::Put {
                        value: encode_string(v).into_owned(),
                        expires_at: if opt.keep {
                            old.and_then(|e| e.expires_at)
                        } else {
                            opt.until
                        },
                    }
                }
            })
            .map(Into::into)
            .collect();
        Ok((edits, true))
    })?;
    int(out, i64::from(accepted));
    Ok(())
}
