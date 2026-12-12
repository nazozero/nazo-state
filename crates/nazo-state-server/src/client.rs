//! Live connection records. Registration and management use cold locks.
#[cfg(test)]
mod clock_tests;
pub(crate) mod monitor;
pub(crate) mod pause;
mod replies;
pub(crate) mod tracking;
use crate::{
    resp::{self, Args},
    resp_codec::RespVersion,
    session::Wake,
};
pub(crate) use replies::ReplyState;
use std::{
    collections::BTreeMap,
    io,
    net::{Shutdown, SocketAddr, TcpStream},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicBool, AtomicU8, AtomicU64, AtomicUsize, Ordering},
    },
    time::Instant,
};

#[derive(Default)]
pub(crate) struct Registry {
    pub(crate) diagnostics: Arc<crate::diagnostics::Stats>,
    pub(crate) active: Arc<AtomicUsize>,
    clients: Mutex<BTreeMap<i64, Weak<Record>>>,
    origin: OnceLock<Instant>,
    tick: AtomicU64,
    pause: Arc<pause::Pause>,
}
pub(crate) struct Record {
    pub id: i64,
    created: Instant,
    origin: OnceLock<Instant>,
    seen: AtomicU64,
    pub closed: AtomicBool,
    pub tracking: AtomicBool,
    pub no_touch: AtomicBool,
    pub monitor: AtomicBool,
    #[cfg(feature = "replication")]
    replication_role: AtomicU8,
    last_command: AtomicU64,
    tracker: OnceLock<Weak<tracking::Hub>>,
    pushes: OnceLock<Mutex<tracking::Queue>>,
    pub unblock: AtomicU8,
    pub waiting: AtomicBool,
    pub postponed: AtomicBool,
    executing: AtomicBool,
    // A cached upstream identity survives partial resynchronization. Transport
    // replacement and CLIENT KILL share this cold-path lock.
    socket: Mutex<Option<TcpStream>>,
    notification: Mutex<Option<(Weak<Wake>, usize)>>,
    fields: Mutex<Fields>,
}
struct Fields {
    name: Vec<u8>,
    user: Vec<u8>,
    library: Vec<u8>,
    library_version: Vec<u8>,
    remote: Option<SocketAddr>,
    local: Option<SocketAddr>,
    db: u64,
    protocol: RespVersion,
    subscriptions: usize,
    pattern_subscriptions: usize,
    shard_subscriptions: usize,
    no_evict: bool,
    command: &'static str,
}
pub(crate) fn text_reply(out: &mut Vec<u8>, text: &[u8], version: RespVersion) {
    if version == RespVersion::Resp2 {
        resp::bulk(out, Some(text));
    } else {
        out.extend_from_slice(resp::numeric_line(
            &mut [0; 24],
            b'=',
            (text.len() + 4) as i64,
        ));
        out.extend_from_slice(b"txt:");
        out.extend_from_slice(text);
        out.extend_from_slice(b"\r\n");
    }
}
impl Record {
    pub(crate) fn slow_identity(&self) -> (Vec<u8>, Vec<u8>) {
        let fields = self.fields.lock().unwrap();
        (
            fields
                .remote
                .map_or_else(|| "?:0".into(), |address| address.to_string())
                .into_bytes(),
            fields.name.clone(),
        )
    }
    pub(crate) fn new(id: i64) -> Arc<Self> {
        Arc::new(Self {
            id,
            created: Instant::now(),
            origin: OnceLock::new(),
            seen: AtomicU64::new(0),
            closed: AtomicBool::new(false),
            tracking: AtomicBool::new(false),
            no_touch: AtomicBool::new(false),
            monitor: AtomicBool::new(false),
            #[cfg(feature = "replication")]
            replication_role: AtomicU8::new(0),
            last_command: AtomicU64::new(0),
            tracker: OnceLock::new(),
            pushes: OnceLock::new(),
            unblock: AtomicU8::new(0),
            waiting: AtomicBool::new(false),
            postponed: AtomicBool::new(false),
            executing: AtomicBool::new(false),
            socket: Mutex::new(None),
            notification: Mutex::new(None),
            fields: Mutex::new(Fields {
                name: Vec::new(),
                user: b"default".to_vec(),
                library: Vec::new(),
                library_version: Vec::new(),
                remote: None,
                local: None,
                db: 0,
                protocol: RespVersion::Resp2,
                subscriptions: 0,
                pattern_subscriptions: 0,
                shard_subscriptions: 0,
                no_evict: false,
                command: "NULL",
            }),
        })
    }
    #[cfg(feature = "replication")]
    pub(crate) fn set_master(&self) {
        self.replication_role.store(1, Ordering::Release);
    }
    #[cfg(feature = "replication")]
    pub(crate) fn set_replica(&self) {
        self.replication_role.store(2, Ordering::Release);
    }
    pub(crate) fn socket(&self, socket: &TcpStream) -> io::Result<()> {
        let transport = socket.try_clone()?;
        let mut current = self.socket.lock().unwrap();
        if current.is_some() && !self.closed.load(Ordering::Acquire) {
            return Err(io::Error::other("client socket already registered"));
        }
        *current = Some(transport);
        self.closed.store(false, Ordering::Release);
        let mut fields = self.fields.lock().unwrap();
        fields.remote = Some(socket.peer_addr()?);
        fields.local = Some(socket.local_addr()?);
        Ok(())
    }
    pub(crate) fn disconnect(&self) {
        let mut socket = self.socket.lock().unwrap();
        self.closed.store(true, Ordering::Release);
        // Cached master metadata must not retain the disconnected descriptor.
        let previous = socket.take();
        drop(socket);
        drop(previous);
    }
    pub(crate) fn state(
        &self,
        name: &[u8],
        user: &[u8],
        db: u64,
        protocol: RespVersion,
        counts: (usize, usize, usize),
    ) {
        let mut fields = self.fields.lock().unwrap();
        #[cfg(feature = "replication")]
        let user = if self.replication_role.load(Ordering::Relaxed) == 1 {
            b"(superuser)".as_slice()
        } else {
            user
        };
        if fields.name != name {
            fields.name = name.to_vec();
        }
        if fields.user != user {
            fields.user = user.to_vec();
        }
        fields.db = db;
        fields.protocol = protocol;
        (
            fields.subscriptions,
            fields.pattern_subscriptions,
            fields.shard_subscriptions,
        ) = counts;
    }
    pub(crate) fn bind_notification(&self, wake: &Arc<Wake>, slot: usize) {
        *self.notification.lock().unwrap() = Some((Arc::downgrade(wake), slot));
    }
    #[cfg(all(test, feature = "replication"))]
    pub(crate) fn notification_lock_for_test(&self) -> &Mutex<Option<(Weak<Wake>, usize)>> {
        &self.notification
    }
    pub(crate) fn connection_state(
        &self,
        name: &[u8],
        user: &[u8],
        db: u64,
        protocol: RespVersion,
    ) {
        let mut fields = self.fields.lock().unwrap();
        #[cfg(feature = "replication")]
        let user = if self.replication_role.load(Ordering::Relaxed) == 1 {
            b"(superuser)".as_slice()
        } else {
            user
        };
        if fields.name != name {
            fields.name = name.to_vec();
        }
        if fields.user != user {
            fields.user = user.to_vec();
        }
        fields.db = db;
        fields.protocol = protocol;
    }
    pub(crate) fn wait(&self, wake: &Arc<Wake>, slot: usize) {
        self.bind_notification(wake, slot);
        self.waiting.store(true, Ordering::Release);
    }
    pub(crate) fn wake(&self) {
        if let Some((wake, slot)) = self.notification.lock().unwrap().as_ref()
            && let Some(wake) = wake.upgrade()
        {
            wake.ready(*slot);
        }
    }
    /// Terminal cancellation can finish notification after an earlier unwind.
    /// Keep the poison bit and release this guard before touching Wake's slots.
    pub(crate) fn wake_terminal(&self) {
        let notification = {
            let notification = self
                .notification
                .lock()
                .unwrap_or_else(|poison| poison.into_inner());
            notification
                .as_ref()
                .and_then(|(wake, slot)| wake.upgrade().map(|wake| (wake, *slot)))
        };
        if let Some((wake, slot)) = notification {
            wake.ready_terminal(slot);
        }
    }
    /// Irreversible service teardown. A poisoned notification must not retain
    /// the socket or suppress the independent wake pipe cancellation.
    pub(crate) fn close_terminal(&self) {
        self.closed.store(true, Ordering::Release);
        let socket = self
            .socket
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .take();
        if let Some(socket) = socket {
            let _ = socket.shutdown(Shutdown::Both);
        }
        self.wake_terminal();
    }
    fn kill(&self, current: i64) {
        let socket = self.socket.lock().unwrap();
        self.closed.store(true, Ordering::Release);
        if self.id != current
            && let Some(socket) = socket.as_ref()
        {
            let _ = socket.shutdown(Shutdown::Both);
        }
        drop(socket);
        self.wake();
    }
    #[cfg(feature = "replication")]
    pub(crate) fn observe_at(&self, at: Instant) {
        if let Some(origin) = self.origin.get() {
            self.seen.store(
                at.saturating_duration_since(*origin)
                    .as_millis()
                    .min(u128::from(u64::MAX)) as u64,
                Ordering::Relaxed,
            );
        }
    }
    pub(crate) fn note_command(&self, args: Args<'_>) {
        let verb = args.at(0);
        // Repeated short, registered verbs already have their canonical bytes
        // in the client record. Never infer a family or an unknown verb from
        // its prefix, trailing zero padding, or the long-command marker.
        if verb.len() <= 8 {
            let last = self.last_command.load(Ordering::Relaxed);
            let bytes = last.to_le_bytes();
            if last != 0
                && last >> 63 == 0
                && bytes.get(verb.len()).is_none_or(|b| *b == 0)
                && bytes[..verb.len()].eq_ignore_ascii_case(verb)
            {
                return;
            }
        }
        self.record_command(args);
    }

    fn record_command(&self, args: Args<'_>) {
        let verb = args.at(0);
        if verb.len() <= 8 {
            let mut packed = [0u8; 8];
            packed[..verb.len()].copy_from_slice(verb);
            packed.make_ascii_lowercase();
            if matches!(
                &packed[..verb.len()],
                b"get"
                    | b"set"
                    | b"mget"
                    | b"mset"
                    | b"del"
                    | b"unlink"
                    | b"exists"
                    | b"incr"
                    | b"decr"
                    | b"incrby"
                    | b"decrby"
                    | b"getset"
                    | b"getdel"
                    | b"getex"
                    | b"setex"
                    | b"psetex"
                    | b"setnx"
                    | b"strlen"
                    | b"expire"
                    | b"pexpire"
                    | b"expireat"
                    | b"persist"
                    | b"ttl"
                    | b"pttl"
                    | b"lpush"
                    | b"rpush"
                    | b"lpop"
                    | b"rpop"
                    | b"lrange"
                    | b"llen"
                    | b"hset"
                    | b"hget"
                    | b"hmget"
                    | b"hdel"
                    | b"hgetall"
                    | b"sadd"
                    | b"srem"
                    | b"scard"
                    | b"zadd"
                    | b"zrem"
                    | b"zrange"
                    | b"zscore"
                    | b"zcard"
                    | b"xadd"
                    | b"xrange"
                    | b"xread"
                    | b"blpop"
                    | b"brpop"
                    | b"ping"
                    | b"echo"
            ) {
                self.last_command
                    .store(u64::from_le_bytes(packed), Ordering::Release);
                return;
            }
        }
        if let Some((_, metadata)) = crate::commands::metadata::resolve(args) {
            self.fields.lock().unwrap().command = metadata.lookup;
            self.last_command.store(1 << 63, Ordering::Release);
        }
    }
    pub(crate) fn reset_options(&self) {
        self.no_touch.store(false, Ordering::Release);
        self.fields.lock().unwrap().no_evict = false;
    }
    pub(crate) fn description(&self) -> String {
        let tracking = self.tracking_description();
        let fields = self.fields.lock().unwrap();
        let now = self
            .origin
            .get()
            .map_or(0, |origin| origin.elapsed().as_millis() as u64);
        let idle = now.saturating_sub(self.seen.load(Ordering::Relaxed)) / 1000;
        let subscribed =
            fields.subscriptions + fields.pattern_subscriptions + fields.shard_subscriptions > 0;
        let mut flags = String::new();
        #[cfg(feature = "replication")]
        match self.replication_role.load(Ordering::Acquire) {
            1 => flags.push('M'),
            2 => flags.push('S'),
            _ => {}
        }
        if self.monitor.load(Ordering::Acquire) {
            flags.push('O');
        }
        if subscribed {
            flags.push('P');
        }
        if self.waiting.load(Ordering::Acquire) {
            flags.push('b');
        }
        if let Some((bcast, broken, _)) = tracking {
            flags.push('t');
            if broken {
                flags.push('R');
            }
            if bcast {
                flags.push('B');
            }
        }
        if fields.no_evict {
            flags.push('e');
        }
        if self.no_touch.load(Ordering::Acquire) {
            flags.push('T');
        }
        if flags.is_empty() {
            flags.push('N');
        }
        let packed = self.last_command.load(Ordering::Acquire);
        let bytes = packed.to_le_bytes();
        let command = if packed != 0 && packed >> 63 == 0 {
            std::str::from_utf8(&bytes[..bytes.iter().position(|b| *b == 0).unwrap_or(8)]).unwrap()
        } else {
            fields.command
        };
        let redir = tracking.map_or(-1, |(_, _, redir)| redir);
        let addresses = match (fields.remote, fields.local) {
            (Some(remote), Some(local)) => format!(" addr={remote} laddr={local}"),
            _ => String::new(),
        };
        format!(
            "id={}{addresses} name={} age={} idle={idle} flags={flags} db={} sub={} psub={} ssub={} cmd={command} user={} redir={redir} resp={} lib-name={} lib-ver={}\n",
            self.id,
            String::from_utf8_lossy(&fields.name),
            self.created.elapsed().as_secs(),
            fields.db,
            fields.subscriptions,
            fields.pattern_subscriptions,
            fields.shard_subscriptions,
            String::from_utf8_lossy(&fields.user),
            if fields.protocol == RespVersion::Resp3 {
                3
            } else {
                2
            },
            String::from_utf8_lossy(&fields.library),
            String::from_utf8_lossy(&fields.library_version)
        )
    }
}
impl Registry {
    #[cfg(all(test, feature = "lua"))]
    pub(crate) fn waiting_for_test(&self, id: i64) -> Option<bool> {
        let records = self.clients.lock().unwrap();
        let record = records.get(&id)?.upgrade()?;
        Some(record.waiting.load(Ordering::Acquire))
    }
    #[cfg(all(test, feature = "lua"))]
    pub(crate) fn notification_slot_for_test(&self, id: i64) -> Option<usize> {
        let record = {
            let records = self.clients.lock().unwrap();
            records.get(&id)?.upgrade()?
        };
        let notification = record.notification.lock().unwrap();
        notification.as_ref().map(|(_, slot)| *slot)
    }
    pub(crate) fn register(&self, record: &Arc<Record>) {
        let origin = *self.origin.get_or_init(Instant::now);
        let _ = record.origin.set(origin);
        self.clients
            .lock()
            .unwrap()
            .insert(record.id, Arc::downgrade(record));
        self.observe(record);
    }
    pub(crate) fn tick(&self, at: Instant) -> u64 {
        let origin = self.origin.get_or_init(|| at);
        let millis = at.saturating_duration_since(*origin).as_millis() as u64;
        // A sample within the published millisecond needs no shared write.
        // Concurrent newer samples still participate in the atomic maximum.
        if millis > self.tick.load(Ordering::Relaxed) {
            self.tick.fetch_max(millis, Ordering::Relaxed);
        }
        millis
    }
    pub(crate) fn observe(&self, record: &Record) {
        record
            .seen
            .store(self.tick.load(Ordering::Relaxed), Ordering::Relaxed);
    }
    pub(crate) fn idle_expired(&self, record: &Record, seconds: u64) -> bool {
        if seconds == 0
            || record.waiting.load(Ordering::Acquire)
            || record.monitor.load(Ordering::Acquire)
        {
            return false;
        }
        #[cfg(feature = "replication")]
        if record.replication_role.load(Ordering::Acquire) != 0 {
            return false;
        }
        if self
            .tick
            .load(Ordering::Relaxed)
            .saturating_sub(record.seen.load(Ordering::Relaxed))
            <= seconds.saturating_mul(1000)
        {
            return false;
        }
        let fields = record.fields.lock().unwrap();
        fields.subscriptions + fields.pattern_subscriptions + fields.shard_subscriptions == 0
    }
    fn live(&self) -> Vec<Arc<Record>> {
        let mut records = self.clients.lock().unwrap();
        let mut live = Vec::new();
        records.retain(|_, record| {
            if let Some(record) = record.upgrade() {
                if !record.closed.load(Ordering::Acquire) {
                    live.push(record);
                    return true;
                }
                // KILL closes the transport before its running storage
                // command necessarily finishes. Admission barriers must still
                // be able to find that in-flight activity.
                return record.executing.load(Ordering::SeqCst);
            }
            false
        });
        live
    }
    pub(crate) fn kill_users(&self, names: &[&[u8]], current: i64) {
        for client in self.live() {
            let matches = names.contains(&client.fields.lock().unwrap().user.as_slice());
            if matches {
                client.kill(current);
            }
        }
    }
    pub(crate) fn command(&self, current: &Arc<Record>, args: Args<'_>, out: &mut Vec<u8>) -> bool {
        if !args.at(0).eq_ignore_ascii_case(b"CLIENT") {
            return false;
        }
        let Some(sub) = args.get(1) else {
            resp::wrong_arity(out, b"client");
            return true;
        };
        let version = current.fields.lock().unwrap().protocol;
        if crate::commands::builtin_help(args, out) {
            return true;
        }
        if sub.eq_ignore_ascii_case(b"INFO") {
            if args.len() != 2 {
                resp::wrong_arity(out, b"client|info");
            } else {
                text_reply(out, current.description().as_bytes(), version);
            }
        } else if sub.eq_ignore_ascii_case(b"LIST") {
            let mut ids = Vec::new();
            let mut kind = None;
            let mut i = 2;
            while i < args.len() {
                if args.at(i).eq_ignore_ascii_case(b"TYPE") && i + 1 < args.len() {
                    kind = Some(args.at(i + 1));
                    i += 2;
                } else if args.at(i).eq_ignore_ascii_case(b"ID") && i + 1 < args.len() {
                    for raw in args.tail(i + 1) {
                        let Some(id) = integer(raw) else {
                            resp::error(out, "-ERR value is not an integer or out of range");
                            return true;
                        };
                        ids.push(id);
                    }
                    i = args.len();
                } else {
                    resp::error(out, "-ERR syntax error");
                    return true;
                }
            }
            if kind.is_some_and(|kind| {
                ![
                    b"normal".as_slice(),
                    b"master",
                    b"slave",
                    b"replica",
                    b"pubsub",
                ]
                .iter()
                .any(|name| kind.eq_ignore_ascii_case(name))
            }) {
                resp::error(
                    out,
                    &format!(
                        "-ERR Unknown client type '{}'",
                        String::from_utf8_lossy(kind.unwrap())
                    ),
                );
                return true;
            }
            let mut text = String::new();
            for client in self.live() {
                if (ids.is_empty() || ids.contains(&client.id))
                    && kind.is_none_or(|kind| has_type(&client, kind))
                {
                    text.push_str(&client.description());
                }
            }
            text_reply(out, text.as_bytes(), version);
        } else if sub.eq_ignore_ascii_case(b"KILL") {
            if args.len() < 3 {
                resp::wrong_arity(out, b"client|kill");
                return true;
            }
            let legacy = args.len() == 3;
            let (mut id, mut kind, mut user, mut address, mut local, mut age) =
                (None, None, None, None, None, None);
            let mut skip = !legacy;
            if legacy {
                address = Some(args.at(2));
            } else {
                if !args.len().is_multiple_of(2) {
                    resp::error(out, "-ERR syntax error");
                    return true;
                }
                for i in (2..args.len()).step_by(2) {
                    let (option, value) = (args.at(i), args.at(i + 1));
                    if option.eq_ignore_ascii_case(b"ID") {
                        id = integer(value);
                        if id.is_none() {
                            resp::error(out, "-ERR value is not an integer or out of range");
                            return true;
                        }
                        if id.is_some_and(|id| id <= 0) {
                            resp::error(out, "-ERR client-id should be greater than 0");
                            return true;
                        }
                    } else if option.eq_ignore_ascii_case(b"TYPE") {
                        kind = Some(value);
                    } else if option.eq_ignore_ascii_case(b"USER") {
                        user = Some(value);
                    } else if option.eq_ignore_ascii_case(b"ADDR") {
                        address = Some(value);
                    } else if option.eq_ignore_ascii_case(b"LADDR") {
                        local = Some(value);
                    } else if option.eq_ignore_ascii_case(b"MAXAGE") {
                        age = integer(value).filter(|n| *n >= 0);
                        if age.is_none() {
                            resp::error(out, "-ERR value is not an integer or out of range");
                            return true;
                        }
                    } else if option.eq_ignore_ascii_case(b"SKIPME")
                        && (value.eq_ignore_ascii_case(b"yes") || value.eq_ignore_ascii_case(b"no"))
                    {
                        skip = value.eq_ignore_ascii_case(b"yes");
                    } else {
                        resp::error(out, "-ERR syntax error");
                        return true;
                    }
                }
            }
            if kind.is_some_and(|kind| {
                ![
                    b"normal".as_slice(),
                    b"master",
                    b"slave",
                    b"replica",
                    b"pubsub",
                ]
                .iter()
                .any(|name| kind.eq_ignore_ascii_case(name))
            }) {
                resp::error(
                    out,
                    &format!(
                        "-ERR Unknown client type '{}'",
                        String::from_utf8_lossy(kind.unwrap())
                    ),
                );
                return true;
            }
            let mut count = 0;
            for client in self.live() {
                if skip && client.id == current.id
                    || id.is_some_and(|id| id != client.id)
                    || kind.is_some_and(|kind| !has_type(&client, kind))
                    || age.is_some_and(|age| client.created.elapsed().as_secs() < age as u64)
                {
                    continue;
                }
                let fields = client.fields.lock().unwrap();
                if user.is_some_and(|user| user != fields.user)
                    || address.is_some_and(|address| {
                        fields
                            .remote
                            .is_none_or(|remote| remote.to_string().as_bytes() != address)
                    })
                    || local.is_some_and(|local| {
                        fields
                            .local
                            .is_none_or(|endpoint| endpoint.to_string().as_bytes() != local)
                    })
                {
                    continue;
                }
                drop(fields);
                client.kill(current.id);
                count += 1;
            }
            if legacy {
                if count > 0 {
                    out.extend_from_slice(resp::OK);
                } else {
                    resp::error(out, "-ERR No such client");
                }
            } else {
                resp::int(out, count);
            }
        } else if sub.eq_ignore_ascii_case(b"UNBLOCK") {
            if !(3..=4).contains(&args.len()) {
                resp::wrong_arity(out, b"client|unblock");
                return true;
            }
            let Some(id) = integer(args.at(2)) else {
                resp::error(out, "-ERR value is not an integer or out of range");
                return true;
            };
            let mode = if args
                .get(3)
                .is_none_or(|value| value.eq_ignore_ascii_case(b"TIMEOUT"))
            {
                1
            } else if args.at(3).eq_ignore_ascii_case(b"ERROR") {
                2
            } else {
                resp::error(out, "-ERR CLIENT UNBLOCK reason should be TIMEOUT or ERROR");
                return true;
            };
            let record = self
                .clients
                .lock()
                .unwrap()
                .get(&id)
                .and_then(Weak::upgrade);
            let blocked = record.is_some_and(|record| {
                if record.waiting.load(Ordering::Acquire)
                    && !record.postponed.load(Ordering::Acquire)
                {
                    record.unblock.store(mode, Ordering::Release);
                    record.wake();
                    true
                } else {
                    false
                }
            });
            resp::int(out, i64::from(blocked));
        } else if sub.eq_ignore_ascii_case(b"SETINFO") {
            if args.len() != 4 {
                resp::wrong_arity(out, b"client|setinfo");
            } else if args.at(3).iter().any(|byte| !(b'!'..=b'~').contains(byte)) {
                resp::error(
                    out,
                    "-ERR Client info cannot contain spaces, newlines or special characters.",
                );
            } else {
                let mut fields = current.fields.lock().unwrap();
                if args.at(2).eq_ignore_ascii_case(b"LIB-NAME") {
                    fields.library = args.at(3).to_vec();
                    out.extend_from_slice(resp::OK);
                } else if args.at(2).eq_ignore_ascii_case(b"LIB-VER") {
                    fields.library_version = args.at(3).to_vec();
                    out.extend_from_slice(resp::OK);
                } else {
                    resp::error(
                        out,
                        &format!(
                            "-ERR Unrecognized option '{}'",
                            String::from_utf8_lossy(args.at(2))
                        ),
                    );
                }
            }
        } else if sub.eq_ignore_ascii_case(b"NO-TOUCH") {
            if args.len() != 3 {
                resp::wrong_arity(out, b"client|no-touch");
            } else if args.at(2).eq_ignore_ascii_case(b"ON")
                || args.at(2).eq_ignore_ascii_case(b"OFF")
            {
                current
                    .no_touch
                    .store(args.at(2).eq_ignore_ascii_case(b"ON"), Ordering::Release);
                out.extend_from_slice(resp::OK);
            } else {
                resp::error(out, "-ERR syntax error");
            }
        } else if sub.eq_ignore_ascii_case(b"NO-EVICT") {
            if args.len() != 3 {
                resp::wrong_arity(out, b"client|no-evict");
            } else if args.at(2).eq_ignore_ascii_case(b"ON")
                || args.at(2).eq_ignore_ascii_case(b"OFF")
            {
                current.fields.lock().unwrap().no_evict = args.at(2).eq_ignore_ascii_case(b"ON");
                out.extend_from_slice(resp::OK);
            } else {
                resp::error(out, "-ERR syntax error");
            }
        } else {
            return false;
        }
        true
    }
}
fn integer(raw: &[u8]) -> Option<i64> {
    use nazo_state::Codec;
    nazo_state::DecimalI64::decode(raw).ok()
}
fn has_type(client: &Record, kind: &[u8]) -> bool {
    #[cfg(feature = "replication")]
    match client.replication_role.load(Ordering::Acquire) {
        1 => return kind.eq_ignore_ascii_case(b"master"),
        2 => return kind.eq_ignore_ascii_case(b"slave") || kind.eq_ignore_ascii_case(b"replica"),
        _ => {}
    }
    let fields = client.fields.lock().unwrap();
    let subscribed =
        fields.subscriptions + fields.pattern_subscriptions + fields.shard_subscriptions > 0;
    if kind.eq_ignore_ascii_case(b"pubsub") {
        subscribed
    } else {
        kind.eq_ignore_ascii_case(b"normal") && !subscribed
    }
}

#[test]
fn client_verb_reuse_tracks_only_the_same_registered_command() {
    let record = Record::new(42);
    for (raw, expected) in [
        ("GET", "get"),
        ("gEt", "get"),
        ("GETDEL", "getdel"),
        ("GET", "get"),
        ("GET\0", "get"),
        ("EXPIREAT", "expireat"),
        ("expireat", "expireat"),
        ("CONFIG GET", "config|get"),
        ("CONFIG SET", "config|set"),
        ("MGET", "mget"),
    ] {
        let split = raw.find(' ').unwrap_or(raw.len());
        let spans = [(0, split), (split + 1, raw.len())];
        let args = Args::from_spans(
            raw.as_bytes(),
            &spans[..if split == raw.len() { 1 } else { 2 }],
        );
        record.note_command(args);
        assert!(
            record.description().contains(&format!(" cmd={expected} ")),
            "{raw:?}"
        );
    }
}
