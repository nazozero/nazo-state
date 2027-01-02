use super::{Args, Native, NativeBackend, count, hfield, int, io, resp};
use nazo_state::native::SetExpireCondition;

pub(super) fn run(
    db: &Native<impl NativeBackend>,
    name: &[u8],
    a: Args<'_>,
    out: &mut Vec<u8>,
) -> io::Result<bool> {
    if !super::metadata::accepts_arity(name, a.len()) {
        resp::wrong_arity(out, name);
        return Ok(true);
    }
    let key = a.at(1);
    let type_first = |error| hfield::parse_error(db, key, "set", error);
    let results = match name {
        b"SEXPIRE" | b"SPEXPIRE" | b"SEXPIREAT" | b"SPEXPIREAT" => {
            let args = hfield::expire_args::<true>(name, a, db.backend().native_time_millis())
                .map_err(type_first)?;
            let members: Vec<_> = args.fields.clone().map(|pos| a.at(pos)).collect();
            let results = db.smember_expire(key, &members, Some(args.deadline), args.condition)?;
            #[cfg(feature = "replication")]
            hfield::canonical_expire::<true>(a, &args);
            results
        }
        b"SADDEX" => {
            let args = hfield::edit_args::<true>(name, a, db.backend().native_time_millis(), true)?;
            let members: Vec<_> = args.fields.clone().map(|pos| a.at(pos)).collect();
            int(
                out,
                i64::from(db.sadd_ex(key, &members, args.condition, args.deadline)?),
            );
            #[cfg(feature = "replication")]
            hfield::canonical_edit::<true>(name, a, &args, true);
            return Ok(true);
        }
        _ => {
            let members = hfield::fixed_fields::<true>(a).map_err(type_first)?;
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
    count(out, b'*', results.len());
    for result in results {
        int(out, result);
    }
    Ok(true)
}
