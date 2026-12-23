use super::{Args, Engine, WRONGTYPE, is};
use crate::resp::{error, wrong_arity};
use nazo_state::{
    Change,
    native::{decode_string, string_digest},
};
use std::io;

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Comparison {
    Equal,
    Different,
    DigestEqual,
    DigestDifferent,
}

impl Comparison {
    pub(super) fn parse(raw: &[u8]) -> Option<Self> {
        if is(raw, b"IFEQ") {
            Some(Self::Equal)
        } else if is(raw, b"IFNE") {
            Some(Self::Different)
        } else if is(raw, b"IFDEQ") {
            Some(Self::DigestEqual)
        } else if is(raw, b"IFDNE") {
            Some(Self::DigestDifferent)
        } else {
            None
        }
    }
    pub(super) fn accepts(
        self,
        current: Option<&[u8]>,
        expected: &[u8],
    ) -> Result<bool, &'static str> {
        let positive = matches!(self, Self::Equal | Self::DigestEqual);
        let Some(raw) = current else {
            return Ok(!positive);
        };
        let plain = decode_string(raw).map_err(|_| WRONGTYPE)?;
        let equal = if matches!(self, Self::DigestEqual | Self::DigestDifferent) {
            if expected.len() != 16 {
                return Err("-ERR must be exactly 16 hexadecimal characters");
            }
            string_digest(plain).eq_ignore_ascii_case(expected)
        } else {
            plain == expected
        };
        Ok(equal == positive)
    }
}

pub(super) fn digest(
    db: &impl Engine,
    key: &[u8],
    out: &mut Vec<u8>,
    emit: impl FnOnce(&mut Vec<u8>, Option<&[u8]>),
) -> io::Result<()> {
    db.get(key, |value| match value.map(decode_string).transpose() {
        Ok(Some(bytes)) => {
            emit(out, Some(&string_digest(bytes)));
        }
        Ok(None) => {
            emit(out, None);
        }
        Err(_) => error(out, WRONGTYPE),
    })
}

pub(super) fn delete(
    db: &impl Engine,
    a: Args<'_>,
    out: &mut Vec<u8>,
    emit: impl FnOnce(&mut Vec<u8>, i64),
) -> io::Result<()> {
    if a.len() == 2 {
        emit(out, db.delete(a.at(1))? as i64);
        return Ok(());
    }
    if a.len() != 4 {
        wrong_arity(out, a.at(0));
        return Ok(());
    }
    db.update(a.at(1), |entry| {
        let answer = match entry {
            None => Ok(false),
            Some(e) if decode_string(e.value).is_err() => {
                Err("-ERR Key should be of string type if conditions are specified")
            }
            Some(e) => Comparison::parse(a.at(2))
                .ok_or("-ERR Invalid condition. Use IFEQ, IFNE, IFDEQ, or IFDNE")
                .and_then(|cmp| cmp.accepts(Some(e.value), a.at(3))),
        };
        (
            if answer == Ok(true) {
                Change::Delete
            } else {
                Change::Keep
            },
            answer,
        )
    })
    .map(|answer| match answer {
        Ok(ok) => emit(out, i64::from(ok)),
        Err(e) => error(out, e),
    })
}
