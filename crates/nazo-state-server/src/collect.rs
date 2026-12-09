//! Look ahead only into complete requests already received on this connection.
use crate::pipeline::BatchStore;
use crate::resp::{Args, Decoder, Frame};
use std::io;

pub(super) const BATCH_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy)]
enum Keys {
    One,
    All,
    Alternating,
    ReadOne,
    ReadAll,
}

impl Keys {
    fn of(args: Args<'_>) -> Option<Self> {
        let verb = args.at(0);
        if args.len() < 2 {
            return None;
        }
        if [b"GET".as_slice(), b"STRLEN", b"TTL", b"PTTL"]
            .iter()
            .any(|v| verb.eq_ignore_ascii_case(v))
            || (args.len() == 2 && verb.eq_ignore_ascii_case(b"GETEX"))
        {
            Some(Self::ReadOne)
        } else if verb.eq_ignore_ascii_case(b"MGET") || verb.eq_ignore_ascii_case(b"EXISTS") {
            Some(Self::ReadAll)
        } else if verb.eq_ignore_ascii_case(b"DEL") {
            Some(Self::All)
        } else if verb.eq_ignore_ascii_case(b"MSET") {
            Some(Self::Alternating)
        } else if [
            &b"SET"[..],
            b"SETEX",
            b"PSETEX",
            b"GETSET",
            b"GETDEL",
            b"GETEX",
            b"INCR",
            b"DECR",
            b"INCRBY",
            b"DECRBY",
            b"EXPIRE",
            b"PEXPIRE",
            b"EXPIREAT",
            b"PEXPIREAT",
            b"PERSIST",
        ]
        .iter()
        .any(|name| verb.eq_ignore_ascii_case(name))
        {
            Some(Self::One)
        } else {
            None
        }
    }

    fn can_write(self) -> bool {
        !matches!(self, Self::ReadOne | Self::ReadAll)
    }

    fn add<'a>(&self, args: Args<'a>, keys: &mut Vec<&'a [u8]>) {
        match self {
            Self::One | Self::ReadOne => keys.push(args.at(1)),
            Self::All | Self::ReadAll => keys.extend(args.tail(1)),
            Self::Alternating => keys.extend(args.tail(1).step_by(2)),
        }
    }

    fn count(&self, args: Args<'_>) -> usize {
        match self {
            Self::One | Self::ReadOne => 1,
            Self::All | Self::ReadAll => args.len() - 1,
            Self::Alternating => args.len() / 2,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn execute(
    db: &impl BatchStore,
    id: u64,
    version: crate::resp_codec::RespVersion,
    first: Args<'_>,
    input: &[u8],
    remaining: usize,
    out: &mut Vec<u8>,
    record: &crate::client::Record,
) -> io::Result<Option<(usize, usize)>> {
    let Some(first_keys) = Keys::of(first) else {
        return Ok(None);
    };
    if !first_keys.can_write() {
        return Ok(None);
    }
    let mut key_count = first_keys.count(first);
    let mut through_write = 0;
    let mut parsed = Vec::new();
    let mut next = Decoder::default();
    let mut offset = 0;
    let mut arguments = 0;
    let window = &input[..input.len().min(crate::REPLY_BATCH)];
    while parsed.len() < remaining && offset < window.len() {
        next.advance(offset);
        let Ok(Some(Frame::Command(end))) = next.parse(window) else {
            break;
        };
        let args = next.command(window);
        let Some(keys) = Keys::of(args) else { break };
        key_count += keys.count(args);
        if key_count > nazo_state::MAX_WRITE_KEYS {
            break;
        }
        let next_argument = arguments + args.len();
        parsed.push((arguments..next_argument, keys, end));
        arguments = next_argument;
        if keys.can_write() {
            through_write = parsed.len();
        }
        offset = end;
    }
    parsed.truncate(through_write);
    if parsed.is_empty() {
        return Ok(None);
    }

    let mut keys = Vec::with_capacity(key_count);
    first_keys.add(first, &mut keys);
    for (range, spec, _) in &parsed {
        spec.add(next.arguments(window, range.clone()), &mut keys);
    }
    keys.sort_unstable();
    keys.dedup();
    let commands = std::iter::once(first).chain(
        parsed
            .iter()
            .map(|(range, _, _)| next.arguments(window, range.clone())),
    );
    // Prefixing preserves order within a database. The private batch indexes logical
    // keys while the journal and the shared shards receive their physical names.
    let count = nazo_state::DatabaseId(id).with_keys(&keys, |physical| {
        crate::pipeline::run(db, commands, &keys, physical, out, version, record)
    })?;
    if count == 0 {
        return Ok(None);
    }
    let extra = count - 1;
    let bytes = if extra == 0 { 0 } else { parsed[extra - 1].2 };
    Ok(Some((bytes, extra)))
}
