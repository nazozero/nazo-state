use crate::{
    commands::{Adapter, native_error},
    engine::Engine,
    resp::{self, Args},
};
use nazo_state::native::{HashFieldset, Native};
use std::{collections::BTreeMap, io, sync::Arc};

type FieldsetMap = BTreeMap<Vec<u8>, Arc<HashFieldset>>;

#[derive(Clone, Default)]
pub(super) struct Fieldsets(Option<Box<FieldsetMap>>);

pub(super) fn validate(args: Args<'_>, out: &mut Vec<u8>) -> bool {
    if args.len() < 2 {
        resp::wrong_arity(out, b"himport");
        return false;
    }
    let sub = args.at(1);
    let (name, arity) = if sub.eq_ignore_ascii_case(b"PREPARE") {
        (b"himport|prepare".as_slice(), -4)
    } else if sub.eq_ignore_ascii_case(b"SET") {
        (b"himport|set".as_slice(), -5)
    } else if sub.eq_ignore_ascii_case(b"DISCARD") {
        (b"himport|discard".as_slice(), 3)
    } else if sub.eq_ignore_ascii_case(b"DISCARDALL") {
        (b"himport|discardall".as_slice(), 2)
    } else {
        resp::unknown_command(out, args);
        return false;
    };
    if (arity < 0 && args.len() < (-arity) as usize) || (arity > 0 && args.len() != arity as usize)
    {
        resp::wrong_arity(out, name);
        false
    } else {
        true
    }
}

impl Fieldsets {
    pub(super) fn execute(
        &mut self,
        db: &impl Engine,
        args: Args<'_>,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        if !args.at(0).eq_ignore_ascii_case(b"HIMPORT") {
            return Ok(false);
        }
        if !validate(args, out) {
            return Ok(true);
        }
        #[cfg(feature = "replication")]
        let effects =
            crate::replication::effects::Command::begin(db, db.replication_database(), args);
        #[cfg(feature = "replication")]
        let reply_start = out.len();
        let sub = args.at(1);
        if sub.eq_ignore_ascii_case(b"PREPARE") {
            let fields: Vec<_> = args.tail(3).collect();
            match HashFieldset::prepare(&fields) {
                Ok(fieldset) => {
                    self.0
                        .get_or_insert_with(Default::default)
                        .insert(args.at(2).to_vec(), Arc::new(fieldset));
                    out.extend_from_slice(resp::OK);
                }
                Err(error) => native_error(out, &error),
            }
        } else if sub.eq_ignore_ascii_case(b"SET") {
            let fieldset = self.0.as_ref().and_then(|sets| sets.get(args.at(3)));
            let values: Vec<_> = args.tail(4).collect();
            match Native::new(Adapter::new(db)).himport(
                args.at(2),
                fieldset.map(Arc::as_ref),
                &values,
            ) {
                Ok(()) => out.extend_from_slice(resp::OK),
                Err(error) if error.kind() == io::ErrorKind::InvalidInput => {
                    native_error(out, &error)
                }
                #[cfg(not(feature = "search"))]
                Err(error) if nazo_state::native::catalog::missing_search(&error) => {
                    native_error(out, &error)
                }
                Err(error) => return Err(error),
            }
        } else if sub.eq_ignore_ascii_case(b"DISCARD") {
            let removed = self
                .0
                .as_mut()
                .is_some_and(|sets| sets.remove(args.at(2)).is_some());
            if self.0.as_ref().is_some_and(|sets| sets.is_empty()) {
                self.0 = None;
            }
            resp::int(out, i64::from(removed));
        } else {
            resp::int(out, self.0.take().map_or(0, |sets| sets.len()) as i64);
        }
        #[cfg(feature = "replication")]
        effects.finish(db, db.replication_database(), args, &out[reply_start..]);
        Ok(true)
    }
}
