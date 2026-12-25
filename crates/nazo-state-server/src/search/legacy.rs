//! Legacy document access uses the attached physical document identity. It does
//! not use the result display name or the search loader's failed-open flag.
use super::{header, loader};
#[cfg(feature = "lua")]
use crate::commands::CommandBudget as _;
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

pub(crate) fn canonical(verb: &[u8]) -> &[u8] {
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

fn read_document(
    db: &impl Engine,
    id: DatabaseId,
    index: &SearchIndex,
    name: &[u8],
    max_bytes: usize,
) -> io::Result<Option<loader::Fields>> {
    let attached = id.with_key(name, |physical| index.document_sequence(physical).is_some());
    if !attached {
        return Ok(None);
    }
    let Some(fields) = loader::read_bounded(db, id, index.schema().source, name, max_bytes)? else {
        return Ok(None);
    };
    // The old GET/MGET API exposes hash fields, not JSON content.
    Ok(Some(if index.schema().source == DocumentKind::Json {
        loader::Fields::Hash(Vec::new())
    } else {
        fields
    }))
}

fn wire_document(
    fields: Option<&loader::Fields>,
    version: RespVersion,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    let Some(fields) = fields else {
        out.extend_from_slice(resp::nil(version));
        return Ok(());
    };
    header(out, b'*', fields.len() * 2);
    for (field, value) in fields.iter()? {
        resp::bulk(out, Some(field));
        resp::bulk(out, Some(value));
    }
    Ok(())
}

#[cfg(feature = "lua")]
pub struct LegacyPage {
    pub(crate) documents: Vec<Option<nazo_state::native::search::DocumentFields>>,
    pub(crate) multi: bool,
    pub(crate) bound: usize,
}
#[cfg(feature = "lua")]
impl LegacyPage {
    pub(crate) fn append(&self, out: &mut Vec<u8>, version: RespVersion) -> io::Result<()> {
        if self.multi {
            header(out, b'*', self.documents.len());
        }
        for document in &self.documents {
            wire_document(document.as_ref(), version, out)?;
        }
        Ok(())
    }
}

pub(super) fn execute(
    db: &impl Engine,
    id: DatabaseId,
    index: &SearchIndex,
    a: Args<'_>,
    version: RespVersion,
    out: &mut Vec<u8>,
    execution: &mut crate::commands::NativeExecution<'_>,
) -> io::Result<bool> {
    let verb = a.at(0);
    if verb.eq_ignore_ascii_case(b"FT.GET") || verb.eq_ignore_ascii_case(b"FT.MGET") {
        let multi = verb.eq_ignore_ascii_case(b"FT.MGET");
        let n = if multi { a.len() - 2 } else { 1 };
        #[cfg(feature = "lua")]
        if execution.sink.is_some() || execution.budget.reply_limits().is_some() {
            let limits = execution
                .budget
                .reply_limits()
                .unwrap_or(crate::commands::ReplyLimits::SERVICE);
            let mut nodes = 1usize;
            let mut bound = 16usize;
            let invalid = || super::invalid("ERR search reply exceeds budget");
            if n.saturating_add(1) > limits.nodes {
                return Err(invalid());
            }
            let mut documents = Vec::new();
            for name in a.tail(2).take(n) {
                let doc = read_document(
                    db,
                    id,
                    index,
                    name,
                    limits
                        .value_bytes
                        .min(limits.frame_bytes.saturating_sub(bound)),
                )?;
                nodes += 1;
                if let Some(fields) = &doc {
                    nodes = nodes.saturating_add(fields.len().saturating_mul(2));
                    for (key, value) in fields.iter()? {
                        if key.len() > limits.value_bytes || value.len() > limits.value_bytes {
                            return Err(invalid());
                        }
                        bound = bound.saturating_add(key.len() + value.len() + 32);
                    }
                }
                if nodes > limits.nodes || bound > limits.frame_bytes {
                    return Err(invalid());
                }
                documents.push(doc);
            }
            let mut page = Some(LegacyPage {
                documents,
                multi,
                bound,
            });
            let read = crate::engine::ReadReply::LegacyDocuments(&mut page);
            if let Some(emit) = execution.sink.as_deref_mut() {
                emit(out, read);
            } else {
                read.append(out, version);
            }
            return Ok(true);
        }
        if multi {
            header(out, b'*', n);
        }
        for name in a.tail(2).take(n) {
            let document = read_document(db, id, index, name, usize::MAX)?;
            wire_document(document.as_ref(), version, out)?;
        }
    } else if verb.eq_ignore_ascii_case(b"FT.DEL") {
        // Redis's legacy callback deletes the selected database key even when
        // it is outside this index, has another type, or carries an option other
        // than the historical DD token.
        let removed = id.with_key(a.at(2), |physical| db.delete(physical))?;
        #[cfg(feature = "lua")]
        if let Some(emit) = execution.sink.as_deref_mut() {
            emit(out, crate::engine::ReadReply::Integer(i64::from(removed)));
            return Ok(true);
        }
        let _ = execution;
        resp::int(out, i64::from(removed));
    } else {
        return Ok(false);
    }
    Ok(true)
}
