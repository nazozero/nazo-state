//! Connection-local MULTI queue over a single atomic store write set.
use crate::{
    engine::{Engine, execute_version},
    pipeline::{Rows, Staged},
    resp::{self, Args, error},
    resp_codec::RespVersion,
};
use nazo_state::{Change, DatabaseId, EntryRef, KeyWatch, MAX_WRITE_KEYS};
use std::{io, time::Instant};

const QUEUE_BYTES: usize = 256 * 1024;

#[derive(Default)]
pub(super) struct Transaction {
    commands: Vec<Command>,
    bytes: usize,
    poisoned: bool,
}

// WATCH stores physical keys because SELECT outside MULTI does not unwatch.
#[derive(Default)]
pub(super) struct Watches(Vec<(Vec<u8>, KeyWatch)>);

impl Watches {
    pub(super) fn register(&mut self, db: &impl Engine, id: u64, args: Args<'_>) -> io::Result<()> {
        let mut pending = Vec::<Vec<u8>>::new();
        for key in args.tail(1) {
            if key.len() > 4096 {
                return Err(io::Error::other("watch key too large"));
            }
            DatabaseId(id).with_key(key, |physical| -> io::Result<()> {
                if !self.0.iter().any(|(key, _)| key == physical)
                    && !pending.iter().any(|key| key == physical)
                {
                    if pending.len() + self.0.len() == MAX_WRITE_KEYS {
                        return Err(io::Error::other("watch key limit exceeded"));
                    }
                    pending.push(physical.to_vec());
                }
                Ok(())
            })?;
        }
        let refs: Vec<_> = pending.iter().map(Vec::as_slice).collect();
        let tokens = db.watch_keys(&refs)?;
        self.0.extend(pending.into_iter().zip(tokens));
        Ok(())
    }
}

struct Command {
    data: Vec<u8>,
    spans: Vec<(usize, usize)>,
    keys: Keys,
}

enum Keys {
    None,
    First,
    All,
    Alternating,
}

fn plan(a: Args<'_>) -> Result<Keys, &'static str> {
    let verb = a.at(0);
    let is = |v: &[u8]| verb.eq_ignore_ascii_case(v);
    let n = a.len();
    if is(b"UNWATCH") {
        return (n == 1)
            .then_some(Keys::None)
            .ok_or("wrong number of arguments");
    }
    if is(b"PING") {
        return (n <= 2)
            .then_some(Keys::None)
            .ok_or("wrong number of arguments");
    }
    if is(b"MGET") || is(b"DEL") || is(b"EXISTS") {
        return (n >= 2)
            .then_some(Keys::All)
            .ok_or("wrong number of arguments");
    }
    if is(b"MSET") {
        return (n >= 3 && n % 2 == 1)
            .then_some(Keys::Alternating)
            .ok_or("wrong number of arguments");
    }
    if is(b"SET") {
        return (n >= 3)
            .then_some(Keys::First)
            .ok_or("wrong number of arguments");
    }
    if [
        b"GET".as_slice(),
        b"TTL",
        b"PTTL",
        b"STRLEN",
        b"INCR",
        b"DECR",
        b"GETDEL",
    ]
    .iter()
    .any(|verb| is(verb))
    {
        return (n == 2)
            .then_some(Keys::First)
            .ok_or("wrong number of arguments");
    }
    if [b"INCRBY".as_slice(), b"DECRBY", b"GETSET", b"SETNX"]
        .iter()
        .any(|verb| is(verb))
    {
        return (n == 3)
            .then_some(Keys::First)
            .ok_or("wrong number of arguments");
    }
    if is(b"SETEX") || is(b"PSETEX") {
        return (n == 4)
            .then_some(Keys::First)
            .ok_or("wrong number of arguments");
    }
    Err("command not supported in MULTI")
}

impl Transaction {
    pub(super) fn queue(&mut self, args: Args<'_>, out: &mut Vec<u8>) {
        let Ok(keys) = plan(args).inspect_err(|reason| {
            self.poisoned = true;
            out.extend_from_slice(b"-ERR ");
            error(out, reason);
        }) else {
            return;
        };
        let len = args.tail(0).map(<[u8]>::len).sum::<usize>();
        // Account for all copied bytes and argument metadata, including empties.
        let footprint = len + args.len() * size_of::<(usize, usize)>() + size_of::<Command>();
        if self.commands.len() == MAX_WRITE_KEYS || self.bytes + footprint > QUEUE_BYTES {
            self.poisoned = true;
            error(out, "-ERR transaction queue limit exceeded");
            return;
        }
        let mut command = Command {
            data: Vec::with_capacity(len),
            spans: Vec::with_capacity(args.len()),
            keys,
        };
        for arg in args.tail(0) {
            let from = command.data.len();
            command.data.extend_from_slice(arg);
            command.spans.push((from, command.data.len()));
        }
        self.bytes += footprint;
        self.commands.push(command);
        out.extend_from_slice(b"+QUEUED\r\n");
    }

    pub(super) fn execute(
        self,
        db: &impl Engine,
        id: u64,
        ver: RespVersion,
        watches: Option<&Watches>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        if self.poisoned {
            error(
                out,
                "-EXECABORT Transaction discarded because of previous errors.",
            );
            return Ok(());
        }
        let mut keys = Vec::new();
        for command in &self.commands {
            let args = command.args();
            match command.keys {
                Keys::None => {}
                Keys::First => keys.push(args.at(1)),
                Keys::All => keys.extend(args.tail(1)),
                Keys::Alternating => keys.extend(args.tail(1).step_by(2)),
            }
        }
        keys.sort_unstable();
        keys.dedup();
        if keys.len() > MAX_WRITE_KEYS {
            error(out, "-EXECABORT transaction key limit exceeded");
            return Ok(());
        }
        let mut reply = Vec::new();
        reply.extend_from_slice(resp::numeric_line(
            &mut [0; 24],
            b'*',
            self.commands.len() as i64,
        ));
        let committed = DatabaseId(id).with_keys(&keys, |physical| {
            let mut locked = Vec::new();
            let physical = if let Some(watches) = watches {
                locked.extend_from_slice(physical);
                for (key, _) in &watches.0 {
                    if !locked.contains(&key.as_slice()) {
                        locked.push(key);
                    }
                }
                if locked.len() > MAX_WRITE_KEYS {
                    reply.clear();
                    error(&mut reply, "-EXECABORT transaction key limit exceeded");
                    return Ok(true);
                }
                &locked
            } else {
                physical
            };
            db.commit_commands(physical, |original| {
                let at = Instant::now();
                // All watched keys, including those in other DBs and not
                // mentioned by any queued command, are locked here.
                if watches.is_some_and(|w| w.0.iter().any(|(_, token)| !token.unchanged_at(at))) {
                    return Ok(((0..original.len()).map(|_| Change::Keep).collect(), false));
                }
                let mut rows = AtomicRows::new(original, at);
                let staged = Staged::new(&keys, &mut rows);
                for command in &self.commands {
                    let args = command.args();
                    if args.at(0).eq_ignore_ascii_case(b"UNWATCH") {
                        reply.extend_from_slice(resp::OK);
                        continue;
                    }
                    let close = execute_version(&staged, args, &mut reply, ver)?;
                    if close || reply.len() > resp::MAX_FRAME {
                        return Err(io::Error::other("transaction result exceeds service limit"));
                    }
                }
                Ok((rows.changes, true))
            })
        })?;
        if committed {
            out.extend_from_slice(&reply);
        } else {
            out.extend_from_slice(match ver {
                RespVersion::Resp2 => b"*-1\r\n",
                RespVersion::Resp3 => b"_\r\n",
            });
        }
        Ok(())
    }
}

impl Command {
    fn args(&self) -> Args<'_> {
        Args::from_spans(&self.data, &self.spans)
    }
}

pub(super) struct AtomicRows<'a> {
    original: &'a [Option<EntryRef<'a, [u8]>>],
    pub(super) changes: Vec<Change<Vec<u8>>>,
    at: Instant,
}

impl<'a> AtomicRows<'a> {
    pub(super) fn new(original: &'a [Option<EntryRef<'a, [u8]>>], at: Instant) -> Self {
        Self {
            original,
            at,
            changes: (0..original.len()).map(|_| Change::Keep).collect(),
        }
    }
}

impl Rows for AtomicRows<'_> {
    fn entry(&self, index: usize) -> Option<EntryRef<'_, [u8]>> {
        let value = match self.changes.get(index)? {
            Change::Keep => self.original[index]?,
            Change::Put { value, expires_at } => EntryRef {
                value: value.as_slice(),
                expires_at: *expires_at,
            },
            Change::Delete => return None,
        };
        if value.expires_at.is_some_and(|d| d <= self.at) {
            None
        } else {
            Some(value)
        }
    }

    fn set(&mut self, index: usize, change: Change<Vec<u8>>) -> io::Result<()> {
        if !matches!(change, Change::Keep)
            && (!matches!(change, Change::Delete) || self.entry(index).is_some())
        {
            self.changes[index] = change;
        }
        Ok(())
    }

    fn expire(&mut self, _index: usize, _at: Option<Instant>) -> io::Result<()> {
        // No standalone deadline-only command is admitted until its staged
        // representation can avoid copying large preexisting values.
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "transaction deadline edit",
        ))
    }
}
