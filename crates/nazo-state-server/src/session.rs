pub(crate) mod pubsub;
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
    pub(super) embedded_sweep: std::sync::atomic::AtomicU64,
    pub(super) config: crate::config::Config,
    pub(super) clients: crate::client::Registry,
    pub(super) acl: crate::acl::Acl,
    pub(super) debugger: crate::debug::Debugger,
    pub(super) vector_single_threaded: std::sync::atomic::AtomicBool,
    pub(super) cluster: Option<Arc<crate::cluster::Cluster>>,
    pub(super) shards: PubSub,
    pub(super) channels: PubSub,
    pub(super) server_info: std::sync::OnceLock<(String, u16)>,
    pub(super) primary: Arc<crate::replication::primary::Primary>,
    pub(super) follower: Arc<crate::replication::follower::Follower>,
    pub(super) databases: crate::database::DatabaseLimit,
    pub(super) scripts: crate::script::Scripts,
    pub(super) search: crate::search::Catalog,
    pub(super) lists: Arc<crate::blocking_list::Broker>,
    pub(super) streams: Arc<crate::blocking_stream::Broker>,
}

pub(super) enum Blocked {
    Pause(crate::cluster::failover::Pause),
    ClientPause(crate::client::pause::Wait),
    Replicas(crate::replication::Wait),
    List(crate::blocking_list::Block),
    Stream(crate::blocking_stream::Block),
}

impl Blocked {
    fn key_wait(&self) -> Option<bool> {
        match self {
            Self::List(_) => Some(true),
            Self::Stream(wait) => Some(wait.writes()),
            _ => None,
        }
    }
    fn timeout_deadline(&self) -> Option<std::time::Instant> {
        match self {
            Self::List(wait) => wait.deadline,
            Self::Stream(wait) => wait.timeout_deadline(),
            _ => None,
        }
    }
    pub(super) fn postponed(&self) -> bool {
        matches!(self, Self::Pause(_) | Self::ClientPause(_))
    }
    pub(super) fn deadline(&self) -> Option<std::time::Instant> {
        match self {
            Self::Pause(pause) => Some(pause.deadline()),
            Self::ClientPause(pause) => pause.deadline(),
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
            Self::Pause(pause) => Ok(pause.poll()),
            Self::ClientPause(pause) => Ok(pause.poll()),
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
    pub(super) fn new(_broker: &'a PubSub, waiters: &'a Waiters) -> Self {
        Self {
            broker: &waiters.channels,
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

struct Unsubscribing {
    earlier_messages: usize,
    kind: &'static [u8],
    acks: std::vec::IntoIter<(Option<Arc<[u8]>>, usize)>,
}
struct Subscriber {
    inbox: Subscription,
    unsubscribing: Option<Unsubscribing>,
}
pub(super) struct Session {
    pub(super) record: Arc<crate::client::Record>,
    pub(super) replies: crate::client::ReplyState,
    reply_handled: bool,
    wait_timeout: Vec<u8>,
    wait_pause: Option<crate::client::pause::Wait>,
    auth: crate::acl::Auth,
    local: bool,
    pub(super) db: u64,
    pub(super) version: RespVersion,
    sub: Option<Box<Subscriber>>,
    shard_sub: Option<Box<Subscriber>>,
    transaction: Option<Box<crate::transaction::Transaction>>,
    pub(super) wait: Option<Box<Blocked>>,
    watches: Option<Box<crate::transaction::Watches>>,
    himports: crate::himport::Fieldsets,
    pub(super) asking: bool,
    pub(super) readonly: bool,
    cluster_slot: Option<u16>,
    pub(super) replica_port: u16,
    pub(super) write_offset: i64,
    name: Vec<u8>,
    id: i64,
}

impl Default for Session {
    fn default() -> Self {
        static ID: AtomicI64 = AtomicI64::new(1);
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let record = crate::client::Record::new(id);
        Self {
            auth: crate::acl::Auth::new(&record),
            record,
            replies: Default::default(),
            reply_handled: false,
            wait_timeout: Vec::new(),
            wait_pause: None,
            local: true,
            db: 0,
            version: RespVersion::Resp2,
            sub: None,
            shard_sub: None,
            transaction: None,
            wait: None,
            watches: None,
            himports: Default::default(),
            name: Vec::new(),
            replica_port: 0,
            asking: false,
            readonly: false,
            cluster_slot: None,
            write_offset: 0,
            id,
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

fn drain_subscription(
    slot: &mut Option<Box<Subscriber>>,
    version: RespVersion,
    out: &mut Vec<u8>,
    shard: bool,
) -> io::Result<bool> {
    let Some(sub) = slot else {
        return Ok(false);
    };
    while out.len() < crate::REPLY_BATCH {
        if let Some(change) = &mut sub.unsubscribing {
            if change.earlier_messages == 0 {
                if let Some((name, remaining)) = change.acks.next() {
                    ack(out, version, change.kind, name.as_deref(), remaining);
                    continue;
                }
                sub.unsubscribing = None;
                if sub.inbox.is_empty() {
                    *slot = None;
                    return Ok(false);
                }
            } else {
                change.earlier_messages -= 1;
            }
        }
        let Some(msg) = sub.inbox.try_recv()? else {
            if sub.inbox.is_empty() {
                *slot = None;
            }
            return Ok(false);
        };
        push_header(out, version, if msg.pattern.is_some() { 4 } else { 3 });
        if let Some(pattern) = &msg.pattern {
            bulk(out, Some(b"pmessage"));
            bulk(out, Some(pattern));
        } else {
            bulk(out, Some(if shard { b"smessage" } else { b"message" }));
        }
        bulk(out, Some(&msg.channel));
        bulk(out, Some(&msg.payload));
    }
    Ok(true)
}

impl Session {
    pub(super) fn finish_command(&mut self, out: &mut Vec<u8>, start: usize) {
        if !std::mem::take(&mut self.reply_handled) {
            self.replies.filter(out, start);
        }
        self.replies.complete();
    }

    pub(super) fn register_wait(
        &mut self,
        _args: Args<'_>,
        delivery: &mut Delivery<'_>,
        slot: usize,
    ) -> io::Result<()> {
        self.wait_pause = None;
        if self.wait.as_deref().is_some_and(Blocked::postponed) {
            self.record.postponed.store(true, Ordering::Release);
            self.record.wait(&delivery.notifier()?, slot);
            // Recheck once after registration, covering a transition that
            // finished just before the notification destination was installed.
            self.record.wake();
            return Ok(());
        }
        self.record.postponed.store(false, Ordering::Release);
        self.record.wait(&delivery.notifier()?, slot);
        self.wait_timeout.clear();
        if self.version == RespVersion::Resp3 {
            self.wait_timeout.extend_from_slice(b"_\r\n");
        } else {
            self.wait_timeout.extend_from_slice(b"*-1\r\n");
        }
        Ok(())
    }
    pub(super) fn poll_wait(
        &mut self,
        db: &impl crate::engine::Engine,
        clients: &crate::client::Registry,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        if self.record.closed.load(Ordering::Acquire) {
            return Err(io::ErrorKind::NotConnected.into());
        }
        let action = self.record.unblock.swap(0, Ordering::AcqRel);
        let wait = self.wait.as_mut().unwrap();
        let ready = if action == 2 {
            resp::error(out, "-UNBLOCKED client unblocked via CLIENT UNBLOCK");
            true
        } else if action == 1 {
            if let Blocked::Replicas(wait) = &**wait {
                wait.reply(out);
            } else {
                out.extend_from_slice(&self.wait_timeout);
            }
            true
        } else if let Some(writes) = wait.key_wait() {
            let admission = clients.admit(&self.record, false, false, || Some(writes));
            match admission {
                crate::client::pause::Admission::Blocked(pause) => {
                    if wait
                        .timeout_deadline()
                        .is_some_and(|at| at <= std::time::Instant::now())
                    {
                        out.extend_from_slice(&self.wait_timeout);
                        true
                    } else {
                        self.wait_pause = Some(pause);
                        false
                    }
                }
                _guard => {
                    self.wait_pause = None;
                    wait.poll(db, self.version, out)?
                }
            }
        } else {
            wait.poll(db, self.version, out)?
        };
        if ready {
            self.wait_pause = None;
            self.record.waiting.store(false, Ordering::Release);
            self.record.postponed.store(false, Ordering::Release);
        }
        Ok(ready)
    }
    pub(super) fn wait_deadline(&self) -> Option<std::time::Instant> {
        let wait = self.wait.as_ref()?;
        if let Some(pause) = &self.wait_pause {
            match (pause.deadline(), wait.timeout_deadline()) {
                (Some(left), Some(right)) => Some(left.min(right)),
                (left, right) => left.or(right),
            }
        } else {
            wait.deadline()
        }
    }
    fn sync_record(&self) {
        self.record.state(
            &self.name,
            self.auth.name(),
            self.db,
            self.version,
            (
                self.sub
                    .as_ref()
                    .map_or(0, |sub| sub.inbox.channels().len()),
                self.sub
                    .as_ref()
                    .map_or(0, |sub| sub.inbox.patterns().len()),
                self.shard_sub
                    .as_ref()
                    .map_or(0, |sub| sub.inbox.channels().len()),
            ),
        );
    }
    pub(super) fn bind_authority(&mut self, acl: &crate::acl::Acl) {
        self.auth.set_client_id(self.id);
        self.auth.initialize(acl);
    }
    pub(super) fn authorize(
        &mut self,
        acl: &crate::acl::Acl,
        args: Args<'_>,
        out: &mut Vec<u8>,
    ) -> bool {
        self.auth.set_client_id(self.id);
        self.auth.authorize(acl, args, out) && self.subscribed_admission(args, out)
    }
    pub(super) fn authority_scope(&self) -> Option<crate::acl::Current> {
        self.auth.enter()
    }
    pub(super) fn authority_unrestricted(&self) -> bool {
        self.auth.unrestricted()
    }
    pub(super) fn with_local(mut self, local: bool) -> Self {
        self.local = local;
        self
    }
    fn reset(&mut self, _waiters: &Waiters) {
        self.auth.reset(&_waiters.acl);
        self.replies.reset();
        self.db = 0;
        self.version = RespVersion::Resp2;
        self.sub = None;
        self.shard_sub = None;
        self.transaction = None;
        self.watches = None;
        self.himports = Default::default();
        self.asking = false;
        self.readonly = false;
        self.cluster_slot = None;
        self.name.clear();
        self.sync_record();
    }
    fn subscribed(&self) -> bool {
        self.sub
            .as_ref()
            .into_iter()
            .chain(self.shard_sub.as_ref())
            .any(|s| !s.inbox.is_empty())
    }
    pub(super) fn ack_pending(&self) -> bool {
        self.sub
            .as_ref()
            .into_iter()
            .chain(self.shard_sub.as_ref())
            .any(|s| s.unsubscribing.is_some())
    }
    pub(super) fn drain(&mut self, out: &mut Vec<u8>) -> io::Result<bool> {
        let normal = drain_subscription(&mut self.sub, self.version, out, false)?;
        let shards = drain_subscription(&mut self.shard_sub, self.version, out, true)?;
        Ok(normal || shards)
    }
    fn hello(&mut self, a: Args<'_>, out: &mut Vec<u8>, waiters: &Waiters) {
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
                if !self
                    .auth
                    .authenticate(&waiters.acl, a.at(i + 1), a.at(i + 2))
                {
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
        if !self.auth.authenticated() {
            error(
                out,
                "-NOAUTH HELLO must be called with the client already authenticated, otherwise the HELLO <proto> AUTH <user> <pass> option can be used to authenticate the client and select the RESP protocol version at the same time",
            );
            return;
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
        bulk(
            out,
            Some(if waiters.cluster.is_some() {
                b"cluster"
            } else {
                b"standalone"
            }),
        );
        bulk(out, Some(b"role"));
        bulk(
            out,
            Some(if waiters.follower.active() {
                b"slave"
            } else {
                b"master"
            }),
        );
        bulk(out, Some(b"modules"));
        out.extend_from_slice(b"*0\r\n");
    }

    /// Canonical hot commands can bypass connection control only when no
    /// transaction or subscription will consume or restrict them.
    #[inline]
    pub(super) fn poison(&mut self) {
        if let Some(tx) = self.transaction.as_mut() {
            tx.poison();
        }
    }
    pub(super) fn check_slot(&mut self, slot: u16, out: &mut Vec<u8>) {
        if self.transaction.is_some() {
            if self.cluster_slot.is_some_and(|old| old != slot) {
                crate::resp::error(
                    out,
                    "-CROSSSLOT Keys in request don't hash to the same slot",
                );
            } else {
                self.cluster_slot = Some(slot);
            }
        }
    }
    pub(super) fn can_sync(&self) -> bool {
        self.transaction.is_none() && (self.sub.is_none() && self.shard_sub.is_none())
    }
    pub(super) fn may_write(&self, args: Args<'_>) -> bool {
        if let Some(transaction) = &self.transaction {
            args.at(0).eq_ignore_ascii_case(b"EXEC") && transaction.writes()
        } else {
            crate::commands::replica_write(args)
        }
    }
    pub(super) fn pause_barrier(&self, args: Args<'_>) -> bool {
        if let Some(transaction) = &self.transaction {
            args.at(0).eq_ignore_ascii_case(b"EXEC") && transaction.controls_pause()
        } else {
            crate::client::pause::control(args)
        }
    }
    pub(super) fn pause_classification(&self, args: Args<'_>) -> Option<bool> {
        let (name, row) = crate::commands::acl_metadata(args)?;
        let arity = row[1].as_i64()?;
        if args.len() < arity.unsigned_abs() as usize || arity > 0 && args.len() != arity as usize {
            return None;
        }
        if !name.contains('|') {
            let prefix = format!("{name}|");
            if crate::commands::acl_commands()
                .range(prefix.clone()..)
                .next()
                .is_some_and(|(key, _)| key.starts_with(&prefix))
            {
                return None;
            }
        }
        if args.at(0).eq_ignore_ascii_case(b"EXEC") {
            return Some(self.transaction.as_ref().is_some_and(|tx| tx.writes()));
        }
        Some(
            row[2]
                .as_array()?
                .iter()
                .any(|flag| flag == "write" || flag == "may_replicate"),
        )
    }
    pub(super) fn plain_command(&self, verb: &[u8]) -> bool {
        matches!(verb, b"GET" | b"SET" | b"MGET" | b"MSET")
            && self.transaction.is_none()
            && (self.sub.is_none() && self.shard_sub.is_none())
    }

    pub(super) fn transaction<E: crate::engine::Engine>(
        &mut self,
        db: &E,
        args: Args<'_>,
        out: &mut Vec<u8>,
        delivery: &mut Delivery<'_>,
        slot: usize,
    ) -> Option<io::Result<()>> {
        let waiters = delivery.waiters;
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
        if is(b"RESET") {
            if args.len() != 1 {
                resp::wrong_arity(out, verb);
            } else {
                self.reset(waiters);
                out.extend_from_slice(b"+RESET\r\n");
            }
        } else if is(b"WATCH") {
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
                self.cluster_slot = None;
                out.extend_from_slice(resp::OK);
            }
        } else if is(b"EXEC") || is(b"DISCARD") {
            if args.len() != 1 {
                resp::wrong_arity(out, verb);
            } else if let Some(transaction) = self.transaction.take() {
                let watches = self.watches.take();
                if is(b"EXEC") {
                    let mut subscriptions = pubsub::Context::new(
                        &mut self.sub,
                        &mut self.shard_sub,
                        self.version,
                        delivery,
                        slot,
                    );
                    let result = transaction.execute(
                        db,
                        &mut self.db,
                        &mut self.himports,
                        &mut self.replies,
                        self.version,
                        watches.as_deref(),
                        waiters,
                        &mut subscriptions,
                        out,
                    );
                    drop(subscriptions);
                    self.sync_record();
                    self.reply_handled = result.is_ok();
                    return Some(result);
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
        if delivery
            .waiters
            .config
            .command(db, delivery.waiters, a, self.version, out)?
        {
            return Ok(true);
        }
        if a.at(0).eq_ignore_ascii_case(b"CLIENT") {
            if delivery.waiters.clients.pause_command(db, a, out) {
                return Ok(true);
            }
            self.sync_record();
            if delivery.waiters.clients.command(&self.record, a, out) {
                return Ok(true);
            }
        }
        if a.at(0).eq_ignore_ascii_case(b"ACL")
            && a.get(1).is_some_and(|sub| {
                [b"SETUSER".as_slice(), b"DELUSER", b"LOAD"]
                    .iter()
                    .any(|name| sub.eq_ignore_ascii_case(name))
            })
        {
            let handled = db.command_scope(|_| {
                Ok((
                    Vec::new(),
                    delivery
                        .waiters
                        .acl
                        .command(&self.auth, a, self.version, out),
                ))
            })?;
            if a.at(1).eq_ignore_ascii_case(b"DELUSER") && out.starts_with(b":") {
                delivery
                    .waiters
                    .clients
                    .kill_users(&a.tail(2).collect::<Vec<_>>(), self.id);
            }
            return Ok(handled);
        }
        if delivery
            .waiters
            .acl
            .command(&self.auth, a, self.version, out)
        {
            return Ok(true);
        }
        if crate::debug::command(db, self.local, a, delivery.waiters, out) {
            return Ok(true);
        }
        if [b"ASKING".as_slice(), b"READONLY", b"READWRITE"]
            .iter()
            .any(|word| word.eq_ignore_ascii_case(a.at(0)))
        {
            if a.len() != 1 {
                crate::resp::wrong_arity(out, a.at(0));
            } else if delivery.waiters.cluster.is_none() {
                crate::resp::error(out, "-ERR This instance has cluster support disabled");
            } else {
                if a.at(0).eq_ignore_ascii_case(b"ASKING") {
                    self.asking = true;
                } else {
                    self.readonly = a.at(0).eq_ignore_ascii_case(b"READONLY");
                }
                out.extend_from_slice(crate::resp::OK);
            }
            return Ok(true);
        }
        if a.at(0).eq_ignore_ascii_case(b"CLUSTER") {
            if !crate::commands::validate_family(a, out) {
                return Ok(true);
            }
            if let Some(cluster) = delivery.waiters.cluster.as_ref() {
                return cluster.command(db, a, self.version, out);
            }
            crate::resp::error(out, "-ERR This instance has cluster support disabled");
            return Ok(true);
        }
        if a.at(0).eq_ignore_ascii_case(b"INFO") {
            let mut text = String::new();
            let section = |name: &[u8]| {
                a.len() == 1
                    || a.tail(1).any(|s| {
                        s.eq_ignore_ascii_case(name)
                            || s.eq_ignore_ascii_case(b"ALL")
                            || s.eq_ignore_ascii_case(b"DEFAULT")
                    })
            };
            if section(b"SERVER") {
                let (id, port) = delivery
                    .waiters
                    .server_info
                    .get_or_init(|| (crate::replication::primary::id(), 0));
                text.push_str(&format!("# Server\r\nnazo_version:{}\r\nredis_mode:{}\r\nprocess_id:{}\r\nrun_id:{}\r\ntcp_port:{}\r\n",env!("CARGO_PKG_VERSION"),if delivery.waiters.cluster.is_some(){"cluster"}else{"standalone"},std::process::id(),id,port));
            }
            if section(b"CLUSTER") {
                text.push_str(&format!(
                    "# Cluster\r\ncluster_enabled:{}\r\n",
                    u8::from(delivery.waiters.cluster.is_some())
                ));
            }
            if section(b"KEYSPACE") {
                let mut counts = std::collections::BTreeMap::<u64, usize>::new();
                db.visit_live_rows(&mut |key, _| {
                    let id = if key.first() == Some(&255) {
                        let Some(prefix) = key.get(1..9) else {
                            return Ok(());
                        };
                        u64::from_be_bytes(prefix.try_into().unwrap())
                    } else {
                        0
                    };
                    *counts.entry(id).or_default() += 1;
                    Ok(())
                })?;
                text.push_str("# Keyspace\r\n");
                for (id, count) in counts {
                    text.push_str(&format!("db{id}:keys={count}\r\n"));
                }
            }
            if section(b"REPLICATION") {
                text.push_str(
                    &delivery
                        .waiters
                        .follower
                        .info()
                        .unwrap_or_else(|| delivery.waiters.primary.info()),
                );
            }
            crate::client::text_reply(out, text.as_bytes(), self.version);
            return Ok(true);
        }
        if a.at(0).eq_ignore_ascii_case(b"REPLCONF") {
            if a.len() < 3 || a.len().is_multiple_of(2) {
                crate::resp::wrong_arity(out, b"replconf");
            } else {
                for i in (1..a.len()).step_by(2) {
                    if a.at(i).eq_ignore_ascii_case(b"listening-port") {
                        self.replica_port = std::str::from_utf8(a.at(i + 1))
                            .ok()
                            .and_then(|p| p.parse().ok())
                            .unwrap_or(0);
                    }
                }
                out.extend_from_slice(crate::resp::OK);
            }
            return Ok(true);
        }
        if a.at(0).eq_ignore_ascii_case(b"ROLE") && !delivery.waiters.follower.active() {
            if a.len() != 1 {
                crate::resp::wrong_arity(out, b"role");
            } else {
                delivery.waiters.primary.role(out);
            }
            return Ok(true);
        }
        Ok(delivery.waiters.follower.command(a, out)
            || self.command(a, out, delivery, slot)?
            || self
                .himports
                .execute(&crate::database::Database::new(db, self.db), a, out)?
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
            if let Some(mut state) = delivery.waiters.primary.lock_if_active() {
                self.write_offset = crate::replication::primary::Primary::capture(&mut state, db);
            }
            if let Some(wait) = crate::replication::wait(
                a,
                true,
                Some(delivery.waiters.primary.clone()),
                self.write_offset,
                out,
            ) {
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
        if word.eq_ignore_ascii_case(b"TS.READ")
            && a.len() >= 3
            && a.tail(3).any(|p| p.eq_ignore_ascii_case(b"BLOCK"))
        {
            let store = crate::database::Database::new(db, self.db);
            let request = match crate::commands::timeseries::Read::parse(&store, a) {
                Ok(r) => r,
                Err(e) => {
                    crate::commands::native_error(out, &e);
                    return Ok(true);
                }
            };
            let mut block = match crate::blocking_stream::Block::timeseries(
                &delivery.waiters.streams,
                nazo_state::DatabaseId(self.db),
                delivery.notifier()?,
                slot,
                a.at(1),
                request,
            ) {
                Ok(w) => w,
                Err(e) => {
                    error(out, e);
                    return Ok(true);
                }
            };
            if !block.initial(db, self.version, out)? {
                if let Some(deadline) = block.deadline() {
                    delivery.deadlines.insert((deadline, slot));
                }
                self.wait = Some(Box::new(Blocked::Stream(block)));
            }
            return Ok(true);
        }
        if !crate::blocking_list::is_command(word) {
            return Ok(false);
        }
        if !crate::blocking_list::valid_arity(a) {
            resp::wrong_arity(out, word);
            return Ok(true);
        }
        if !E::ATOMIC_COMMANDS {
            error(
                out,
                "-ERR atomic list operations are not supported in this mode",
            );
            return Ok(true);
        }
        let database = nazo_state::DatabaseId(self.db);
        if crate::blocking_list::is_immediate_move(word)
            || word.eq_ignore_ascii_case(b"BZMOVE") && a.at(1) == a.at(2)
        {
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
        let mut wait = match crate::blocking_list::Block::register(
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
        if (self.sub.is_none() && self.shard_sub.is_none())
            && (matches!(verb, b"GET" | b"SET" | b"MSET" | b"MGET")
                || !matches!(
                    verb.first().map(u8::to_ascii_uppercase),
                    Some(b'H' | b'C' | b'P' | b'S' | b'U' | b'A' | b'R')
                ))
        {
            return Ok(false);
        }
        if is(b"RESET") {
            if a.len() != 1 {
                resp::wrong_arity(out, verb);
            } else {
                self.reset(delivery.waiters);
                out.extend_from_slice(b"+RESET\r\n");
            }
            return Ok(true);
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
        }
        if self.replies.command(a, out) {
            return Ok(true);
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
        } else if is(b"AUTH") {
            if a.len() == 2 && delivery.waiters.acl.default_nopass() {
                error(
                    out,
                    "-ERR AUTH <password> called without any password configured for the default user. Are you sure your configuration is correct?",
                );
            } else if a.len() == 2 || a.len() == 3 {
                let (username, password) = if a.len() == 2 {
                    (b"default".as_slice(), a.at(1))
                } else {
                    (a.at(1), a.at(2))
                };
                if self
                    .auth
                    .authenticate(&delivery.waiters.acl, username, password)
                {
                    out.extend_from_slice(resp::OK);
                } else {
                    error(
                        out,
                        "-WRONGPASS invalid username-password pair or user is disabled.",
                    );
                }
            } else {
                resp::wrong_arity(out, verb);
            }
        } else if is(b"HELLO") {
            self.hello(a, out, delivery.waiters);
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
        } else {
            return self.pubsub(a, out, delivery, slot);
        }
        self.sync_record();
        Ok(true)
    }
}
