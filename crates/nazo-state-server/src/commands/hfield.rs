use super::{
    Args, Native, NativeBackend, RespVersion, count, int, integer, invalid, io, item, resp,
};
use nazo_state::native::{HashCondition, HashDeadline, HashExpireCondition};
use std::ops::Range;

fn unknown(token: &[u8]) -> io::Error {
    let token = token.split(|&byte| byte == 0).next().unwrap_or_default();
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("ERR unknown argument: {}", String::from_utf8_lossy(token)),
    )
}

fn timestamp(name: &[u8], token: &[u8], seconds: bool, base: u64) -> io::Result<u64> {
    const MAX_TIME: u64 = (1 << 46) - 1;
    let value = integer::<i64>(token)?;
    if value < 0 {
        return Err(invalid("ERR invalid expire time, must be >= 0"));
    }
    (value as u64)
        .checked_mul(if seconds { 1000 } else { 1 })
        .and_then(|value| value.checked_add(base))
        .filter(|&time| time <= MAX_TIME)
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "ERR invalid expire time in '{}' command",
                    String::from_utf8_lossy(name).to_ascii_lowercase()
                ),
            )
        })
}

fn field_count(token: &[u8], limit: usize, message: &'static str) -> io::Result<usize> {
    integer::<usize>(token)
        .ok()
        .filter(|&n| n > 0 && n <= limit)
        .ok_or_else(|| invalid(message))
}

pub(super) fn fixed_fields<const MEMBERS: bool>(a: Args<'_>) -> io::Result<Vec<&[u8]>> {
    let keyword = if MEMBERS {
        b"MEMBERS".as_slice()
    } else {
        b"FIELDS"
    };
    if !a.at(2).eq_ignore_ascii_case(keyword) {
        return Err(invalid(if MEMBERS {
            "ERR Mandatory argument MEMBERS is missing or not at the right position"
        } else {
            "ERR Mandatory argument FIELDS is missing or not at the right position"
        }));
    }
    let count = field_count(
        a.at(3),
        i64::MAX as usize,
        if MEMBERS {
            "ERR Number of members must be a positive integer"
        } else {
            "ERR Number of fields must be a positive integer"
        },
    )?;
    if count != a.len() - 4 {
        return Err(invalid(if MEMBERS {
            "ERR The `nummembers` parameter must match the number of arguments"
        } else {
            "ERR The `numfields` parameter must match the number of arguments"
        }));
    }
    Ok(a.tail(4).collect())
}

pub(super) struct ExpireArgs {
    pub(super) fields: Range<usize>,
    pub(super) deadline: u64,
    pub(super) condition: HashExpireCondition,
}

pub(super) fn expire_args<const MEMBERS: bool>(
    name: &[u8],
    a: Args<'_>,
    now: u64,
) -> io::Result<ExpireArgs> {
    let deadline = timestamp(
        name,
        a.at(2),
        name.get(1) != Some(&b'P'),
        if name.ends_with(b"AT") { 0 } else { now },
    )?;
    let mut fields = None;
    let mut conditions = 0u8;
    let mut pos = 3;
    let keyword = if MEMBERS {
        b"MEMBERS".as_slice()
    } else {
        b"FIELDS"
    };
    while pos < a.len() {
        let token = a.at(pos);
        if token.eq_ignore_ascii_case(keyword) {
            if fields.is_some() {
                return Err(invalid(if MEMBERS {
                    "ERR MEMBERS keyword specified multiple times"
                } else {
                    "ERR FIELDS keyword specified multiple times"
                }));
            }
            if pos + 2 >= a.len() {
                return Err(invalid(if MEMBERS {
                    "ERR MEMBERS requires at least nummembers and one member argument"
                } else {
                    "ERR FIELDS requires at least numfields and one field argument"
                }));
            }
            let count = field_count(
                a.at(pos + 1),
                i32::MAX as usize,
                if MEMBERS {
                    "ERR Parameter `numMembers` should be greater than 0"
                } else {
                    "ERR Parameter `numFields` should be greater than 0"
                },
            )?;
            let first = pos + 2;
            if count > a.len() - first {
                return Err(invalid("ERR wrong number of arguments"));
            }
            fields = Some(first..first + count);
            pos = first + count;
            continue;
        }
        conditions |= if token.eq_ignore_ascii_case(b"NX") {
            1
        } else if token.eq_ignore_ascii_case(b"XX") {
            2
        } else if token.eq_ignore_ascii_case(b"GT") {
            4
        } else if token.eq_ignore_ascii_case(b"LT") {
            8
        } else {
            return Err(unknown(token));
        };
        pos += 1;
    }
    let fields = fields.ok_or_else(|| {
        invalid(if MEMBERS {
            "ERR missing MEMBERS argument"
        } else {
            "ERR missing FIELDS argument"
        })
    })?;
    let condition = match conditions {
        0 => HashExpireCondition::Always,
        1 => HashExpireCondition::Nx,
        2 => HashExpireCondition::Xx,
        4 => HashExpireCondition::Gt,
        8 => HashExpireCondition::Lt,
        _ => return Err(invalid("ERR Multiple condition flags specified")),
    };
    Ok(ExpireArgs {
        fields,
        deadline,
        condition,
    })
}

pub(super) struct EditArgs {
    pub(super) fields: Range<usize>,
    pub(super) deadline: HashDeadline,
    pub(super) condition: HashCondition,
}

pub(super) fn edit_args<const MEMBERS: bool>(
    name: &[u8],
    a: Args<'_>,
    now: u64,
    set: bool,
) -> io::Result<EditArgs> {
    let mut fields = None;
    let mut deadline = None;
    let mut condition = None;
    let mut pos = 2;
    let keyword = if MEMBERS {
        b"MEMBERS".as_slice()
    } else {
        b"FIELDS"
    };
    let all = if MEMBERS { b"MXX".as_slice() } else { b"FXX" };
    let none = if MEMBERS { b"MNX".as_slice() } else { b"FNX" };
    while pos < a.len() {
        let token = a.at(pos);
        if token.eq_ignore_ascii_case(keyword) {
            if fields.is_some() {
                return Err(invalid(if MEMBERS {
                    "ERR MEMBERS keyword specified multiple times"
                } else {
                    "ERR FIELDS keyword specified multiple times"
                }));
            }
            let Some(number) = a.get(pos + 1) else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "ERR wrong number of arguments for '{}' command",
                        String::from_utf8_lossy(name).to_ascii_lowercase()
                    ),
                ));
            };
            let count = field_count(
                number,
                i32::MAX as usize,
                if MEMBERS {
                    "ERR invalid number of members"
                } else {
                    "ERR invalid number of fields"
                },
            )?;
            let first = pos + 2;
            let count = count * if set && !MEMBERS { 2 } else { 1 };
            if count > a.len() - first {
                return Err(invalid("ERR wrong number of arguments"));
            }
            fields = Some(first..first + count);
            pos = first + count;
            continue;
        }
        if set && (token.eq_ignore_ascii_case(all) || token.eq_ignore_ascii_case(none)) {
            if condition.is_some() {
                return Err(invalid(if MEMBERS {
                    "ERR Only one of MXX or MNX arguments can be specified"
                } else {
                    "ERR Only one of FXX or FNX arguments can be specified"
                }));
            }
            condition = Some(if token.eq_ignore_ascii_case(all) {
                HashCondition::AllExist
            } else {
                HashCondition::NoneExist
            });
            pos += 1;
            continue;
        }
        let has_time = [b"EX".as_slice(), b"PX", b"EXAT", b"PXAT"]
            .iter()
            .any(|word| token.eq_ignore_ascii_case(word));
        let keep = set && token.eq_ignore_ascii_case(b"KEEPTTL");
        let persist = !set && token.eq_ignore_ascii_case(b"PERSIST");
        if !has_time && !keep && !persist {
            return Err(unknown(token));
        }
        if deadline.is_some() {
            return Err(invalid(if set {
                "ERR Only one of EX, PX, EXAT, PXAT or KEEPTTL arguments can be specified"
            } else {
                "ERR Only one of EX, PX, EXAT, PXAT or PERSIST arguments can be specified"
            }));
        }
        deadline = Some(if keep {
            HashDeadline::Keep
        } else if persist {
            HashDeadline::Persist
        } else {
            let value = a
                .get(pos + 1)
                .ok_or_else(|| invalid("ERR missing expire time"))?;
            pos += 1;
            let seconds = token[0].eq_ignore_ascii_case(&b'E');
            HashDeadline::At(timestamp(
                name,
                value,
                seconds,
                if token.len() == 4 { 0 } else { now },
            )?)
        });
        pos += 1;
    }
    Ok(EditArgs {
        fields: fields.ok_or_else(|| {
            invalid(if MEMBERS {
                "ERR missing MEMBERS argument"
            } else {
                "ERR missing FIELDS argument"
            })
        })?,
        deadline: deadline.unwrap_or(if set {
            HashDeadline::Persist
        } else {
            HashDeadline::Keep
        }),
        condition: condition.unwrap_or_default(),
    })
}

// Canonical propagation uses the actual absolute deadline computed at command
// admission. Replaying a relative timeout would extend its lifetime in transit.
#[cfg(feature = "replication")]
pub(super) fn canonical_expire<const MEMBERS: bool>(a: Args<'_>, args: &ExpireArgs) {
    if !crate::replication::effects::collecting() {
        return;
    }
    let deadline = args.deadline.to_string();
    let verb = if MEMBERS {
        b"SPEXPIREAT".as_slice()
    } else {
        b"HPEXPIREAT"
    };
    let mut words = vec![verb, a.at(1), deadline.as_bytes()];
    words.extend(a.tail(3));
    crate::replication::effects::canonical(&words);
}

#[cfg(feature = "replication")]
pub(super) fn canonical_edit<const MEMBERS: bool>(
    name: &[u8],
    a: Args<'_>,
    args: &EditArgs,
    set: bool,
) {
    if !crate::replication::effects::collecting() {
        return;
    }
    let mut words = vec![name, a.at(1)];
    match args.condition {
        HashCondition::Always => {}
        HashCondition::AllExist => words.push(if MEMBERS { b"MXX" } else { b"FXX" }),
        HashCondition::NoneExist => words.push(if MEMBERS { b"MNX" } else { b"FNX" }),
    }
    let deadline;
    match args.deadline {
        HashDeadline::At(at) => {
            deadline = at.to_string();
            words.extend([b"PXAT".as_slice(), deadline.as_bytes()]);
        }
        HashDeadline::Keep if set => words.push(b"KEEPTTL"),
        HashDeadline::Persist if !set => words.push(b"PERSIST"),
        _ => {}
    }
    let count = (args.fields.len() / if set && !MEMBERS { 2 } else { 1 }).to_string();
    words.extend([
        if MEMBERS {
            b"MEMBERS".as_slice()
        } else {
            b"FIELDS"
        },
        count.as_bytes(),
    ]);
    words.extend(args.fields.clone().map(|pos| a.at(pos)));
    crate::replication::effects::canonical(&words);
}

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
) -> io::Result<bool> {
    let minimum = match name {
        b"HEXPIRE" | b"HPEXPIRE" | b"HEXPIREAT" | b"HPEXPIREAT" | b"HSETEX" => 6,
        b"HTTL" | b"HPTTL" | b"HEXPIRETIME" | b"HPEXPIRETIME" | b"HPERSIST" | b"HGETEX"
        | b"HGETDEL" => 5,
        _ => return Ok(false),
    };
    if a.len() < minimum {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let key = a.at(1);
    if name != b"HSETEX" && !matches!(db.key_type(key)?, "hash" | "none") {
        return Err(invalid(
            "WRONGTYPE Operation against a key holding the wrong kind of value",
        ));
    }
    match name {
        b"HEXPIRE" | b"HPEXPIRE" | b"HEXPIREAT" | b"HPEXPIREAT" => {
            let args = expire_args::<false>(name, a, db.backend().native_time_millis())?;
            let fields: Vec<_> = args.fields.clone().map(|pos| a.at(pos)).collect();
            let results = db.hfield_expire(key, &fields, Some(args.deadline), args.condition)?;
            #[cfg(feature = "replication")]
            canonical_expire::<false>(a, &args);
            count(out, b'*', results.len());
            for result in results {
                int(out, result);
            }
        }
        b"HGETEX" | b"HSETEX" => {
            let set = name == b"HSETEX";
            let args = edit_args::<false>(name, a, db.backend().native_time_millis(), set)?;
            if set {
                let fields: Vec<_> = args
                    .fields
                    .clone()
                    .step_by(2)
                    .map(|pos| (a.at(pos), a.at(pos + 1)))
                    .collect();
                int(
                    out,
                    i64::from(db.hset_ex(key, &fields, args.condition, args.deadline)?),
                );
            } else {
                let fields: Vec<_> = args.fields.clone().map(|pos| a.at(pos)).collect();
                let values = db.hget_edit(key, &fields, args.deadline, false)?;
                count(out, b'*', values.len());
                for value in values {
                    item(out, value.as_deref(), version);
                }
            }
            #[cfg(feature = "replication")]
            canonical_edit::<false>(name, a, &args, set);
        }
        b"HGETDEL" => {
            let fields = fixed_fields::<false>(a)?;
            let values = db.hget_edit(key, &fields, HashDeadline::Keep, true)?;
            count(out, b'*', values.len());
            for value in values {
                item(out, value.as_deref(), version);
            }
        }
        _ => {
            let fields = fixed_fields::<false>(a)?;
            let results = if name == b"HPERSIST" {
                db.hfield_expire(key, &fields, None, HashExpireCondition::Always)?
            } else {
                db.hfield_ttls(
                    key,
                    &fields,
                    name.ends_with(b"TIME"),
                    !name.starts_with(b"HP"),
                )?
            };
            count(out, b'*', results.len());
            for result in results {
                int(out, result);
            }
        }
    }
    Ok(true)
}
