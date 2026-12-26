//! Legacy document access uses the attached physical document identity. It does
//! not use the result display name or the search loader's failed-open flag.
use super::{header, loader};
use crate::{
    engine::Engine,
    resp::{self, Args},
    resp_codec::RespVersion,
};
use nazo_state::{
    DatabaseId,
    native::search::{DocumentKind, SearchIndex},
};
use std::io;

pub(super) fn canonical(verb: &[u8]) -> &[u8] {
    for (internal, public) in [
        (b"FT._CREATEIFNX".as_slice(), b"FT.CREATE".as_slice()),
        (b"FT._ALTERIFNX", b"FT.ALTER"),
        (b"FT._DROPINDEXIFX", b"FT.DROPINDEX"),
        (b"FT._DROPIFX", b"FT.DROP"),
        (b"FT._ALIASADDIFNX", b"FT.ALIASADD"),
        (b"FT._ALIASDELIFX", b"FT.ALIASDEL"),
    ] {
        if verb.eq_ignore_ascii_case(internal) {
            return public;
        }
    }
    verb
}

pub(super) fn valid_arity(a: Args<'_>, out: &mut Vec<u8>) -> bool {
    let verb = canonical(a.at(0));
    if (verb.eq_ignore_ascii_case(b"FT.ADD") || verb.eq_ignore_ascii_case(b"FT.SAFEADD"))
        && a.len() < 4
    {
        resp::wrong_arity(out, verb);
        return false;
    }
    if (verb.eq_ignore_ascii_case(b"FT.DROP") || verb.eq_ignore_ascii_case(b"FT.DROPINDEX"))
        && a.len() < 2
    {
        resp::wrong_arity(out, a.at(0));
        return false;
    }
    if (verb.eq_ignore_ascii_case(b"FT.DROP") || verb.eq_ignore_ascii_case(b"FT.DROPINDEX"))
        && !(2..=3).contains(&a.len())
    {
        resp::error(
            out,
            if verb.eq_ignore_ascii_case(b"FT.DROP") {
                "-ERR wrong number of arguments for '_FT.DROP' command"
            } else {
                "-ERR wrong number of arguments for '_FT.DROPINDEX' command"
            },
        );
        return false;
    }
    let valid = if verb.eq_ignore_ascii_case(b"FT.GET") {
        a.len() == 3
    } else if verb.eq_ignore_ascii_case(b"FT.MGET") {
        a.len() >= 3
    } else if verb.eq_ignore_ascii_case(b"FT.DEL") {
        (3..=4).contains(&a.len())
    } else {
        true
    };
    if !valid {
        resp::wrong_arity(out, verb);
    }
    valid
}

fn get(
    db: &impl Engine,
    id: DatabaseId,
    index: &SearchIndex,
    name: &[u8],
    version: RespVersion,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let attached = id.with_key(name, |physical| index.document_sequence(physical).is_some());
    if !attached {
        out.extend_from_slice(resp::nil(version));
        return Ok(());
    }
    let Some(fields) = loader::read(db, id, index.schema().source, name)? else {
        out.extend_from_slice(resp::nil(version));
        return Ok(());
    };
    // The old GET/MGET API exposes hash fields. Indexed JSON documents have an
    // attachment but do not expose JSON content through this hash-only API.
    if index.schema().source == DocumentKind::Json {
        header(out, b'*', 0);
        return Ok(());
    }
    header(out, b'*', fields.len() * 2);
    for (field, value) in fields.iter()? {
        resp::bulk(out, Some(field));
        resp::bulk(out, Some(value));
    }
    Ok(())
}

pub(super) fn execute(
    db: &impl Engine,
    id: DatabaseId,
    index: &SearchIndex,
    a: Args<'_>,
    version: RespVersion,
    out: &mut Vec<u8>,
) -> io::Result<bool> {
    let verb = a.at(0);
    if verb.eq_ignore_ascii_case(b"FT.GET") {
        get(db, id, index, a.at(2), version, out)?;
    } else if verb.eq_ignore_ascii_case(b"FT.MGET") {
        header(out, b'*', a.len() - 2);
        for name in a.tail(2) {
            get(db, id, index, name, version, out)?;
        }
    } else if verb.eq_ignore_ascii_case(b"FT.DEL") {
        // Redis's legacy callback deletes the selected database key even when
        // it is outside this index, has another type, or carries an option other
        // than the historical DD token.
        let removed = id.with_key(a.at(2), |physical| db.delete(physical))?;
        resp::int(out, i64::from(removed));
    } else {
        return Ok(false);
    }
    Ok(true)
}
