use super::{Args, Native, NativeBackend, NativeExecution, RespVersion, hfield, invalid, io, resp};
use nazo_state::native::SetExpireCondition;

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
    mut exec: NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    let minimum = match name {
        b"SEXPIRE" | b"SPEXPIRE" | b"SEXPIREAT" | b"SPEXPIREAT" => 6,
        b"STTL" | b"SPTTL" | b"SEXPIRETIME" | b"SPEXPIRETIME" | b"SPERSIST" | b"SADDEX" => 5,
        _ => return Ok(false),
    };
    if a.len() < minimum {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let key = a.at(1);
    if name != b"SADDEX" && !matches!(db.key_type(key)?, "none" | "set") {
        return Err(invalid(
            "WRONGTYPE Operation against a key holding the wrong kind of value",
        ));
    }
    let results = match name {
        b"SEXPIRE" | b"SPEXPIRE" | b"SEXPIREAT" | b"SPEXPIREAT" => {
            let args = hfield::expire_args::<true>(name, a, db.backend().native_time_millis())?;
            let members: Vec<_> = args.fields.clone().map(|pos| a.at(pos)).collect();
            let results = db.smember_expire(key, &members, Some(args.deadline), args.condition)?;
            #[cfg(feature = "replication")]
            hfield::canonical_expire::<true>(a, &args);
            results
        }
        b"SADDEX" => {
            let args = hfield::edit_args::<true>(name, a, db.backend().native_time_millis(), true)?;
            let members: Vec<_> = args.fields.clone().map(|pos| a.at(pos)).collect();
            super::scalar_integer(
                &mut exec.sink,
                out,
                i64::from(db.sadd_ex(key, &members, args.condition, args.deadline)?),
            );
            #[cfg(feature = "replication")]
            hfield::canonical_edit::<true>(name, a, &args, true);
            return Ok(true);
        }
        _ => {
            let members = hfield::fixed_fields::<true>(a)?;
            if name == b"SPERSIST" {
                db.smember_expire(key, &members, None, SetExpireCondition::Always)?
            } else {
                db.smember_ttls(
                    key,
                    &members,
                    name.ends_with(b"TIME"),
                    !name.starts_with(b"SP"),
                )?
            }
        }
    };
    super::numeric_slice(&mut exec.sink, out, &results, version);
    Ok(true)
}
