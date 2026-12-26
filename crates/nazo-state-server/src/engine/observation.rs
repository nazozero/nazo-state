//! One tracking and replication boundary for wire and native result sinks.
use super::{Args, Engine, NIL, RespVersion, io};

#[inline]
pub(crate) fn observe<const CAPTURE: bool, E: Engine>(
    db: &E,
    args: Args<'_>,
    out: &mut Vec<u8>,
    version: RespVersion,
    run: impl FnOnce(&mut Vec<u8>) -> io::Result<bool>,
) -> io::Result<bool> {
    crate::diagnostics::Probe::set_location(db.replication_database());
    #[cfg(feature = "replication")]
    let effects = if CAPTURE {
        crate::replication::effects::Command::capture(db, db.replication_database(), args)
    } else {
        None
    };
    let read = crate::client::tracking::read(args, db.is_staged());
    let start = out.len();
    let result = run(out);
    #[cfg(not(feature = "search"))]
    let result = crate::indexing::reply(result, out, start, false);
    read.finish(result.is_ok());
    #[cfg(feature = "replication")]
    if result.is_ok() {
        let id = db.replication_database();
        if let Some(effects) = effects {
            effects.finish(db, id, args, out.get(start..).unwrap_or_default());
        }
    }
    if version == RespVersion::Resp3 && out.get(start..) == Some(NIL) {
        out.truncate(start);
        out.extend_from_slice(b"_\r\n");
    }
    result
}
