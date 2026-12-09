use crate::{
    admission::{WakeStream, wake_pair},
    native_io::{RawSocket, raw_socket},
    resp::{self, Args, bulk, error, int},
    resp_codec::RespVersion,
};
use nazo_state::pubsub::{PubSub, Subscription};
use std::{
    collections::{BTreeSet, HashSet},
    io::{self, Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicI64, Ordering},
    },
};

pub(super) struct Wake {
    writer: WakeStream,
    slots: Mutex<HashSet<usize>>,
}

impl Wake {
    pub(super) fn ready(&self, slot: usize) {
        let mut slots = self.slots.lock().unwrap();
        let empty = slots.is_empty();
        slots.insert(slot);
        if empty {
            loop {
                match (&self.writer).write(&[1]) {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    _ => break,
                }
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Waiters {
    pub(super) follower: crate::replication::follower::Follower,
    pub(super) databases: crate::database::DatabaseLimit,
    pub(super) scripts: crate::script::Scripts,
    pub(super) search: crate::search::Catalog,
    pub(super) lists: Arc<crate::blocking_list::Broker>,
    pub(super) streams: Arc<crate::blocking_stream::Broker>,
}

pub(super) enum Blocked {
    Replicas(crate::replication::Wait),
    List(crate::blocking_list::Block),
    Stream(crate::blocking_stream::Block),
}

impl Blocked {
    pub(super) fn deadline(&self) -> Option<std::time::Instant> {
        match self {
            Self::Replicas(w) => w.deadline(),
            Self::List(w) => w.deadline,
            Self::Stream(w) => w.deadline(),
        }
    }

    pub(super) fn poll(
        &mut self,
        db: &impl crate::engine::Engine,
        v: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        match self {
            Self::Replicas(w) => Ok(w.poll(out)),
            Self::List(w) => w.poll(db, v, out),
            Self::Stream(w) => w.poll(db, v, out),
        }
    }
}

/// A worker allocates its shared notification descriptor at the first SUBSCRIBE.
pub(super) struct Delivery<'a> {
    broker: &'a PubSub,
    pub(super) waiters: &'a Waiters,
    pub(super) deadlines: BTreeSet<(std::time::Instant, usize)>,
    pipe: Option<(WakeStream, Arc<Wake>)>,
}

impl<'a> Delivery<'a> {
    pub(super) fn new(broker: &'a PubSub, waiters: &'a Waiters) -> Self {
        Self {
            broker,
            waiters,
            deadlines: BTreeSet::new(),
            pipe: None,
        }
    }
    pub(super) fn notifier(&mut self) -> io::Result<Arc<Wake>> {
        if self.pipe.is_none() {
            let (writer, reader) = wake_pair()?;
            writer.set_nonblocking(true)?;
            reader.set_nonblocking(true)?;
            self.pipe = Some((
                reader,
                Arc::new(Wake {
                    writer,
                    slots: Mutex::default(),
                }),
            ));
        }
        Ok(self.pipe.as_ref().unwrap().1.clone())
    }
    /// An in-process connection has one owner and its own notification
    /// descriptor. Sleep until the same broker wakes the TCP reactor.
    pub(super) fn wait_in_process(
        &mut self,
        deadline: Option<std::time::Instant>,
    ) -> io::Result<()> {
        let timeout = deadline.map(|at| at.saturating_duration_since(std::time::Instant::now()));
        if timeout.is_some_and(|d| d.is_zero()) {
            return Ok(());
        }
        let Some((reader, _)) = &mut self.pipe else {
            match timeout {
                Some(t) => std::thread::sleep(t),
                None => std::thread::park(),
            }
            return Ok(());
        };
        reader.set_read_timeout(timeout)?;
        reader.set_nonblocking(false)?;
        let result = reader.read(&mut [0; 1]);
        reader.set_nonblocking(true)?;
        reader.set_read_timeout(None)?;
        match result {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Err(e)
                if !matches!(
                    e.kind(),
                    io::ErrorKind::Interrupted
                        | io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                ) =>
            {
                return Err(e);
            }
            _ => (),
        }
        self.take_ready()?;
        Ok(())
    }
    fn subscriber(&mut self, slot: usize) -> io::Result<Subscription> {
        let w = self.notifier()?;
        Ok(self
            .broker
            .subscriber(resp::MAX_FRAME, move || w.ready(slot)))
    }
    pub(super) fn fd(&self) -> Option<RawSocket> {
        self.pipe.as_ref().map(|(r, _)| raw_socket(r))
    }
    pub(super) fn take_ready(&self) -> io::Result<HashSet<usize>> {
        let (r, w) = self.pipe.as_ref().unwrap();
        let mut slots = w.slots.lock().unwrap();
        loop {
            match (&*r).read(&mut [0; 16]) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(_) => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(std::mem::take(&mut *slots))
    }
}

enum Acknowledgements {
    All(Vec<Arc<[u8]>>),
    Named(std::vec::IntoIter<(Vec<u8>, usize)>),
}
struct Unsubscribing {
    earlier_messages: usize,
    acks: Acknowledgements,
}
struct Subscriber {
    inbox: Subscription,
    unsubscribing: Option<Unsubscribing>,
}
pub(super) struct Session {
    pub(super) db: u64,
    pub(super) version: RespVersion,
    sub: Option<Box<Subscriber>>,
    transaction: Option<Box<crate::transaction::Transaction>>,
    pub(super) wait: Option<Box<Blocked>>,
    watches: Option<Box<crate::transaction::Watches>>,
    name: Vec<u8>,
    id: i64,
}

impl Default for Session {
    fn default() -> Self {
        static ID: AtomicI64 = AtomicI64::new(1);
        Self {
            db: 0,
            version: RespVersion::Resp2,
            sub: None,
            transaction: None,
            wait: None,
            watches: None,
            name: Vec::new(),
            id: ID.fetch_add(1, Ordering::Relaxed),
        }
    }
}

fn name_ok(s: &[u8]) -> bool {
    s.iter().all(|b| (b'!'..=b'~').contains(b))
}
fn push_header(out: &mut Vec<u8>, ver: RespVersion, n: i64) {
    out.extend_from_slice(resp::numeric_line(
        &mut [0; 24],
        if ver == RespVersion::Resp3 {
            b'>'
        } else {
            b'*'
        },
        n,
    ));
}
fn ack(out: &mut Vec<u8>, ver: RespVersion, kind: &[u8], channel: Option<&[u8]>, n: usize) {
    push_header(out, ver, 3);
    bulk(out, Some(kind));
    if let Some(v) = channel {
        bulk(out, Some(v));
    } else {
        out.extend_from_slice(resp::nil(ver));
    }
    int(out, n as i64);
}

impl Session {
    fn subscribed(&self) -> bool {
        self.sub
            .as_ref()
            .is_some_and(|s| !s.inbox.channels().is_empty())
    }
    pub(super) fn ack_pending(&self) -> bool {
        self.sub.as_ref().is_some_and(|s| s.unsubscribing.is_some())
    }
    pub(super) fn drain(&mut self, out: &mut Vec<u8>) -> io::Result<bool> {
        let Some(sub) = &mut self.sub else {
            return Ok(false);
        };
        while out.len() < crate::REPLY_BATCH {
            if let Some(change) = &mut sub.unsubscribing {
                if change.earlier_messages == 0 {
                    match &mut change.acks {
                        Acknowledgements::All(names) => {
                            if let Some(name) = names.pop() {
                                ack(out, self.version, b"unsubscribe", Some(&name), names.len());
                                continue;
                            }
                        }
                        Acknowledgements::Named(names) => {
                            if let Some((name, remaining)) = names.next() {
                                ack(out, self.version, b"unsubscribe", Some(&name), remaining);
                                continue;
                            }
                        }
                    }
                    sub.unsubscribing = None;
                    if sub.inbox.channels().is_empty() {
                        self.sub = None;
                        return Ok(false);
                    }
                } else {
                    change.earlier_messages -= 1;
                }
            }
            let Some(msg) = sub.inbox.try_recv()? else {
                return Ok(false);
            };
            let parts = [
                Some(b"message".as_slice()),
                Some(&*msg.channel),
                Some(&*msg.payload),
            ];
            let size = resp::array_size_version(&parts, self.version).map_err(io::Error::other)?;
            let start = out.len();
            resp::append_array(out, &parts, size, self.version);
            if self.version == RespVersion::Resp3 {
                out[start] = b'>';
            }
        }
        Ok(true)
    }
    fn hello(&mut self, a: Args<'_>, out: &mut Vec<u8>) {
        let version = match a.get(1) {
            None => self.version,
            Some(b"2") => RespVersion::Resp2,
            Some(b"3") => RespVersion::Resp3,
            _ => {
                error(out, "-NOPROTO unsupported protocol version");
                return;
            }
        };
        let mut i = 2;
        let mut client_name = None;
        while i < a.len() {
            if a.at(i).eq_ignore_ascii_case(b"SETNAME") && i + 1 < a.len() && name_ok(a.at(i + 1)) {
                client_name = Some(a.at(i + 1));
                i += 2;
            } else if a.at(i).eq_ignore_ascii_case(b"AUTH") && i + 2 < a.len() {
                // This loopback service has the single default, passwordless user.
                if a.at(i + 1) != b"default" {
                    error(
                        out,
                        "-WRONGPASS invalid username-password pair or user is disabled.",
                    );
                    return;
                }
                i += 3;
            } else {
                error(out, "-ERR syntax error");
                return;
            }
        }
        if let Some(name) = client_name {
            self.name = name.to_vec();
        }
        self.version = version;
        if version == RespVersion::Resp3 {
            out.extend_from_slice(b"%7\r\n")
        } else {
            out.extend_from_slice(b"*14\r\n")
        }
        bulk(out, Some(b"server"));
        bulk(out, Some(b"nazo-state"));
        bulk(out, Some(b"version"));
        bulk(out, Some(env!("CARGO_PKG_VERSION").as_bytes()));
        bulk(out, Some(b"proto"));
        int(out, if version == RespVersion::Resp3 { 3 } else { 2 });
        bulk(out, Some(b"id"));
        int(out, self.id);
        bulk(out, Some(b"mode"));
        bulk(out, Some(b"standalone"));
        bulk(out, Some(b"role"));
        bulk(out, Some(b"master"));
        bulk(out, Some(b"modules"));
        out.extend_from_slice(b"*0\r\n");
    }

    /// Canonical hot commands can bypass connection control only when no
    /// transaction or subscription will consume or restrict them.
    #[inline]
    pub(super) fn plain_command(&self, verb: &[u8]) -> bool {
        matches!(verb, b"GET" | b"SET" | b"MGET" | b"MSET")
            && self.transaction.is_none()
            && self.sub.is_none()
    }

    pub(super) fn transaction<E: crate::engine::Engine>(
        &mut self,
        db: &E,
        args: Args<'_>,
        out: &mut Vec<u8>,
        waiters: &Waiters,
    ) -> Option<io::Result<()>> {
        if !E::ATOMIC_COMMANDS {
            return None;
        }
        let verb = args.at(0);
        let buffered = self.transaction.is_some();
        if !buffered
            && !matches!(
                (verb.len(), verb.first().map(u8::to_ascii_uppercase)),
                (5, Some(b'M' | b'W')) | (4, Some(b'E')) | (7, Some(b'D' | b'U'))
            )
        {
            return None;
        }
        let is = |word: &[u8]| verb.eq_ignore_ascii_case(word);
        if !buffered && self.version == RespVersion::Resp2 && self.subscribed() {
            return None;
        }
        if is(b"WATCH") {
            if args.len() < 2 {
                resp::wrong_arity(out, verb);
            } else if buffered {
                error(out, "-ERR WATCH inside MULTI is not allowed");
            } else if self
                .watches
                .get_or_insert_with(Box::default)
                .register(db, self.db, args)
                .is_err()
            {
                error(out, "-ERR failed to register watched keys");
            } else {
                out.extend_from_slice(resp::OK);
            }
        } else if is(b"UNWATCH") && !buffered {
            if args.len() != 1 {
                resp::wrong_arity(out, verb);
            } else {
                self.watches = None;
                out.extend_from_slice(resp::OK);
            }
        } else if is(b"MULTI") {
            if args.len() != 1 {
                resp::wrong_arity(out, verb);
            } else if buffered {
                error(out, "-ERR MULTI calls can not be nested");
            } else {
                self.transaction = Some(Box::default());
                out.extend_from_slice(resp::OK);
            }
        } else if is(b"EXEC") || is(b"DISCARD") {
            if args.len() != 1 {
                resp::wrong_arity(out, verb);
            } else if let Some(transaction) = self.transaction.take() {
                let watches = self.watches.take();
                if is(b"EXEC") {
                    return Some(transaction.execute(
                        db,
                        &mut self.db,
                        self.version,
                        watches.as_deref(),
                        waiters,
                        out,
                    ));
                }
                out.extend_from_slice(resp::OK);
            } else {
                error(
                    out,
                    if is(b"EXEC") {
                        "-ERR EXEC without MULTI"
                    } else {
                        "-ERR DISCARD without MULTI"
                    },
                );
            }
        } else if let Some(transaction) = &mut self.transaction {
            transaction.queue(args, out);
        } else {
            return None;
        }
        Some(Ok(()))
    }

    pub(super) fn reject_replica_write(&mut self, out: &mut Vec<u8>) {
        if let Some(tx) = self.transaction.as_mut() {
            tx.poison();
        }
        crate::resp::error(
            out,
            "-READONLY You can't write against a read only replica.",
        );
    }
    pub(super) fn control<E: crate::engine::Engine>(
        &mut self,
        db: &E,
        a: Args<'_>,
        out: &mut Vec<u8>,
        delivery: &mut Delivery<'_>,
        slot: usize,
    ) -> io::Result<bool> {
        Ok(delivery.waiters.follower.command(a, out)
            || self.command(a, out, delivery, slot)?
            || crate::transfer::run(db, self.db, a, out, delivery.waiters)?
            || crate::script::run(
                db,
                nazo_state::DatabaseId(self.db),
                a,
                self.version,
                delivery.waiters,
                out,
            )?
            || crate::search::run(
                db,
                nazo_state::DatabaseId(self.db),
                a,
                self.version,
                &delivery.waiters.search,
                out,
            )?
            || self.blocking_command(db, a, out, delivery, slot)?)
    }
    pub(super) fn blocking_command<E: crate::engine::Engine>(
        &mut self,
        db: &E,
        a: Args<'_>,
        out: &mut Vec<u8>,
        delivery: &mut Delivery<'_>,
        slot: usize,
    ) -> io::Result<bool> {
        let word = a.at(0);
        if crate::replication::is_wait(word) {
            if let Some(wait) = crate::replication::wait(a, true, out) {
                if let Some(at) = wait.deadline() {
                    delivery.deadlines.insert((at, slot));
                }
                self.wait = Some(Box::new(Blocked::Replicas(wait)));
            }
            return Ok(true);
        }
        if word.eq_ignore_ascii_case(b"XREADGROUP") || word.eq_ignore_ascii_case(b"XREAD") {
            return self.blocking_stream(db, a, out, delivery, slot);
        }
        if !crate::blocking_list::is_command(word) {
            return Ok(false);
        }
        if !E::ATOMIC_COMMANDS {
            error(
                out,
                "-ERR atomic list operations are not supported in this mode",
            );
            return Ok(true);
        }
        let database = nazo_state::DatabaseId(self.db);
        if crate::blocking_list::is_immediate_move(word) {
            match crate::blocking_list::Operation::parse(a) {
                Ok(op) => {
                    op.move_now(db, database, a, &delivery.waiters.lists, self.version, out)?
                }
                Err(e) => error(out, e),
            }
            return Ok(true);
        }
        let request = match crate::blocking_list::Request::parse(database, a) {
            Ok(value) => value,
            Err(e) => {
                error(out, e);
                return Ok(true);
            }
        };
        let wake = delivery.notifier()?;
        let wait = match crate::blocking_list::Block::register(
            &delivery.waiters.lists,
            wake,
            slot,
            request,
        ) {
            Ok(wait) => wait,
            Err(e) => {
                error(out, e);
                return Ok(true);
            }
        };
        if !wait.poll(db, self.version, out)? {
            if let Some(at) = wait.deadline {
                delivery.deadlines.insert((at, slot));
            }
            self.wait = Some(Box::new(Blocked::List(wait)));
        }
        Ok(true)
    }

    fn blocking_stream<E: crate::engine::Engine>(
        &mut self,
        db: &E,
        args: Args<'_>,
        out: &mut Vec<u8>,
        delivery: &mut Delivery<'_>,
        slot: usize,
    ) -> io::Result<bool> {
        let word = args.at(0);
        let plain = word.eq_ignore_ascii_case(b"XREAD");
        let mut i = 1;
        while let Some(option) = args.get(i) {
            if option.eq_ignore_ascii_case(b"STREAMS") {
                break;
            }
            if option.eq_ignore_ascii_case(b"BLOCK") {
                let database = nazo_state::DatabaseId(self.db);
                let mut wait = if plain {
                    let request = match crate::commands::PlainRead::parse(args) {
                        Ok(r) => r,
                        Err(e) => {
                            crate::commands::native_error(out, &e);
                            return Ok(true);
                        }
                    };
                    if !E::ATOMIC_COMMANDS {
                        error(
                            out,
                            "-ERR blocking stream reads are not supported in this mode",
                        );
                        return Ok(true);
                    }
                    let wake = delivery.notifier()?;
                    match crate::blocking_stream::Block::plain(
                        &delivery.waiters.streams,
                        database,
                        wake,
                        slot,
                        request,
                        db,
                    ) {
                        Ok(wait) => wait,
                        Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
                            crate::commands::native_error(out, &e);
                            return Ok(true);
                        }
                        Err(e) => return Err(e),
                    }
                } else {
                    let Some(request) = crate::blocking_stream::parse_command(args, out) else {
                        return Ok(true);
                    };
                    if request.has_history() {
                        return Ok(false);
                    }
                    if !E::ATOMIC_COMMANDS {
                        error(
                            out,
                            "-ERR blocking stream reads are not supported in this mode",
                        );
                        return Ok(true);
                    }
                    let wake = delivery.notifier()?;
                    let timeout = request.block.expect("parsed BLOCK option");
                    match crate::blocking_stream::Block::register(
                        &delivery.waiters.streams,
                        database,
                        wake,
                        slot,
                        request,
                        timeout,
                    ) {
                        Ok(wait) => wait,
                        Err(e) => {
                            error(out, e);
                            return Ok(true);
                        }
                    }
                };
                if !wait.initial(db, self.version, out)? {
                    if let Some(at) = wait.deadline() {
                        delivery.deadlines.insert((at, slot));
                    }
                    self.wait = Some(Box::new(Blocked::Stream(wait)));
                }
                return Ok(true);
            }
            i += if option.eq_ignore_ascii_case(b"GROUP") {
                3
            } else if option.eq_ignore_ascii_case(b"COUNT") || option.eq_ignore_ascii_case(b"CLAIM")
            {
                2
            } else {
                1
            };
        }
        Ok(false)
    }

    /// Process connection-level commands before trying the storage pipeline.
    #[inline]
    pub(super) fn command(
        &mut self,
        a: Args<'_>,
        out: &mut Vec<u8>,
        delivery: &mut Delivery<'_>,
        slot: usize,
    ) -> io::Result<bool> {
        let verb = a.at(0);
        let is = |name: &[u8]| verb.eq_ignore_ascii_case(name);
        let v = self.version;
        if self.sub.is_none()
            && (matches!(verb, b"GET" | b"SET" | b"MSET" | b"MGET")
                || !matches!(
                    verb.first().map(u8::to_ascii_uppercase),
                    Some(b'H' | b'C' | b'P' | b'S' | b'U' | b'A')
                ))
        {
            return Ok(false);
        }
        if v == RespVersion::Resp2 && self.subscribed() {
            if is(b"PING") {
                if a.len() <= 2 {
                    out.extend_from_slice(b"*2\r\n");
                    bulk(out, Some(b"pong"));
                    bulk(out, Some(a.get(1).unwrap_or(b"")));
                } else {
                    resp::wrong_arity(out, verb);
                }
                return Ok(true);
            }
            if !(is(b"SUBSCRIBE") || is(b"UNSUBSCRIBE") || is(b"QUIT")) {
                error(out, "-ERR command is not allowed in subscribed mode");
                return Ok(true);
            }
        }
        if is(b"SELECT") {
            if a.len() != 2 {
                error(out, "-ERR wrong number of arguments for 'select' command");
            } else {
                match delivery.waiters.databases.select(a.at(1)) {
                    Ok(index) => {
                        self.db = index;
                        out.extend_from_slice(resp::OK);
                    }
                    Err(message) => error(out, message),
                }
            }
        } else if is(b"CONFIG") && a.get(1).is_some_and(|v| v.eq_ignore_ascii_case(b"GET")) {
            if a.len() < 3 {
                error(
                    out,
                    "-ERR wrong number of arguments for 'config|get' command",
                );
            } else {
                let hit = a.tail(2).any(|pattern| {
                    crate::commands::scan::config_pattern_matches(pattern, b"databases")
                });
                let map = v == RespVersion::Resp3;
                out.extend_from_slice(resp::numeric_line(
                    &mut [0; 24],
                    if map { b'%' } else { b'*' },
                    if hit { if map { 1 } else { 2 } } else { 0 },
                ));
                if hit {
                    bulk(out, Some(b"databases"));
                    match delivery.waiters.databases {
                        crate::database::DatabaseLimit::Redis(n) => {
                            bulk(out, Some(n.to_string().as_bytes()))
                        }
                        crate::database::DatabaseLimit::Sparse => bulk(out, Some(b"unlimited")),
                    };
                }
            }
        } else if is(b"CONFIG")
            && a.len() == 4
            && a.at(1).eq_ignore_ascii_case(b"SET")
            && a.at(2).eq_ignore_ascii_case(b"databases")
        {
            out.extend_from_slice(b"-ERR CONFIG SET failed (possibly related to argument '");
            out.extend_from_slice(a.at(2));
            out.extend_from_slice(b"') - can't set immutable config\r\n");
        } else if is(b"AUTH") {
            match a.len() {
                3 if a.at(1) == b"default" => out.extend_from_slice(resp::OK),
                3 => error(
                    out,
                    "-WRONGPASS invalid username-password pair or user is disabled.",
                ),
                2 => error(out, "-ERR no password is configured for the default user"),
                _ => resp::wrong_arity(out, verb),
            }
        } else if is(b"HELLO") {
            self.hello(a, out);
        } else if is(b"CLIENT")
            && a.get(1).is_some_and(|v| v.eq_ignore_ascii_case(b"GETNAME"))
            && a.len() == 2
        {
            if self.name.is_empty() {
                out.extend_from_slice(resp::nil(v));
            } else {
                bulk(out, Some(&self.name));
            }
        } else if is(b"CLIENT")
            && a.get(1).is_some_and(|v| v.eq_ignore_ascii_case(b"ID"))
            && a.len() == 2
        {
            int(out, self.id);
        } else if is(b"CLIENT")
            && a.get(1).is_some_and(|v| v.eq_ignore_ascii_case(b"SETNAME"))
            && a.len() == 3
        {
            if name_ok(a.at(2)) {
                self.name = a.at(2).to_vec();
                out.extend_from_slice(resp::OK);
            } else {
                error(out, "-ERR invalid client name");
            }
        } else if is(b"SUBSCRIBE") && a.len() > 1 {
            if self.sub.is_none() {
                self.sub = Some(Box::new(Subscriber {
                    inbox: delivery.subscriber(slot)?,
                    unsubscribing: None,
                }));
            }
            let sub = self.sub.as_mut().unwrap();
            for name in a.tail(1) {
                let n = sub.inbox.subscribe(name);
                ack(out, v, b"subscribe", Some(name), n);
            }
        } else if is(b"UNSUBSCRIBE") {
            if let Some(sub) = self.sub.as_mut() {
                let acks = if a.len() == 1 {
                    Acknowledgements::All(sub.inbox.unsubscribe_all())
                } else {
                    let names: Vec<_> = a
                        .tail(1)
                        .map(|name| (name.to_vec(), sub.inbox.unsubscribe(name)))
                        .collect();
                    Acknowledgements::Named(names.into_iter())
                };
                // After membership removal, no later publish on those channels
                // can enter the inbox. Emit the accepted prefix before the ACKs.
                sub.unsubscribing = Some(Unsubscribing {
                    earlier_messages: sub.inbox.pending_messages(),
                    acks,
                });
            } else if a.len() == 1 {
                ack(out, v, b"unsubscribe", None, 0);
            } else {
                for name in a.tail(1) {
                    ack(out, v, b"unsubscribe", Some(name), 0);
                }
            }
        } else if is(b"PUBLISH") && a.len() == 3 {
            int(out, delivery.broker.publish(a.at(1), a.at(2)) as i64);
        } else if is(b"PUBLISH") || is(b"SUBSCRIBE") {
            resp::wrong_arity(out, verb);
        } else {
            return Ok(false);
        }
        Ok(true)
    }
}
