//! Live connection records. Registration and management use cold locks.
#[cfg(test)]
#[path = "../tests/unit/client/clock_tests.rs"]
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

type Clients = Arc<Mutex<BTreeMap<i64, Weak<Record>>>>;

// Only the cold index and the record survive until deregistration. Neither
// the backing store nor the borrowed runtime needs to outlive the last call.
pub(super) struct EmbeddedSlot {
    clients: Clients,
    record: Arc<Record>,
}

impl EmbeddedSlot {
    pub(super) fn record(&self) -> &Record {
        &self.record
    }
}

impl Drop for EmbeddedSlot {
    fn drop(&mut self) {
        let record = &self.record;
        if record.monitor.load(Ordering::Acquire)
            && let Some(stats) = record.registered_stats()
        {
            stats.monitors.disable(record);
        }
        unregister(&self.clients, record);
    }
}

fn unregister(index: &Clients, record: &Arc<Record>) {
    // A concurrent management scan may have removed the entry first.
    if let Ok(mut clients) = index.lock()
        && let std::collections::btree_map::Entry::Occupied(entry) = clients.entry(record.id)
        && std::ptr::eq(entry.get().as_ptr(), Arc::as_ptr(record))
        && !record.executing.load(Ordering::SeqCst)
    {
        entry.remove();
    }
}

#[derive(Default)]
pub(crate) struct Registry {
    pub(crate) diagnostics: Arc<crate::diagnostics::Stats>,
    pub(crate) active: Arc<AtomicUsize>,
    clients: Clients,
    origin: OnceLock<Instant>,
    tick: AtomicU64,
    pause: Arc<pause::Pause>,
}
struct Registration {
    origin: Instant,
    stats: Arc<crate::diagnostics::Stats>,
}
// Exactly one CLIENT UNBLOCK may claim a cancellable wait. A worker
// mailbox and other internal waits stay live without accepting a reason.
const IDLE: u8 = 0;
const INTERNAL: u8 = 1;
pub(super) const CANCELLABLE: u8 = 2;
pub(super) const UNBLOCK_TIMEOUT: u8 = 3;
pub(super) const UNBLOCK_ERROR: u8 = 4;

pub(crate) struct Record {
    pub id: i64,
    created: Instant,
    registration: OnceLock<Registration>,
    seen: AtomicU64,
    pub wal: std::sync::atomic::AtomicU8,
    pub closed: AtomicBool,
    pub tracking: AtomicBool,
    pub no_touch: AtomicBool,
    pub monitor: AtomicBool,
    #[cfg(feature = "replication")]
    replication_role: AtomicU8,
    last_command: AtomicUsize,
    tracker: OnceLock<Weak<tracking::Hub>>,
    pushes: OnceLock<Mutex<tracking::Queue>>,
    wait_state: AtomicU8,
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
// A short reply may finish on the I/O owner. An earlier readiness event
// disarms the optimistic send and requires an explicit wake even on success.
pub(crate) const CHECKPOINT_BUSY: u8 = 253;
pub(crate) const WAL_ARMED: u8 = 254;
pub(crate) const WAL_FAILED: u8 = 255;
impl Record {
    fn finish_wal_status(&self, completion: Result<(), std::io::ErrorKind>, sent: usize) -> bool {
        let result = match completion {
            Ok(()) => 1 + sent as u8,
            Err(std::io::ErrorKind::WouldBlock) => CHECKPOINT_BUSY,
            Err(_) => WAL_FAILED,
        };
        let old = self.wal.swap(result, Ordering::AcqRel);
        old != WAL_ARMED || completion.is_err()
    }

    pub(crate) fn finish_wal_batch(&self, completion: Result<(), std::io::ErrorKind>) -> bool {
        self.finish_wal_status(completion, 0)
    }

    pub(crate) fn finish_wal(&self, completion: Result<(), std::io::ErrorKind>, reply: &[u8]) {
        let ok = completion.is_ok();
        use std::io::Write;
        let sent = if ok && !reply.is_empty() {
            self.socket
                .try_lock()
                .ok()
                .and_then(|socket| {
                    if self.closed.load(Ordering::Acquire) {
                        return None;
                    }
                    socket.as_ref()?.write(reply).ok()
                })
                .unwrap_or(0)
        } else {
            0
        };
        if self.finish_wal_status(completion, sent) || sent != reply.len() {
            self.wake();
        }
    }
}
impl Record {
    pub(super) fn registered_stats(&self) -> Option<&Arc<crate::diagnostics::Stats>> {
        self.registration.get().map(|r| &r.stats)
    }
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
            registration: OnceLock::new(),
            seen: AtomicU64::new(0),
            wal: std::sync::atomic::AtomicU8::new(0),
            closed: AtomicBool::new(false),
            tracking: AtomicBool::new(false),
            no_touch: AtomicBool::new(false),
            monitor: AtomicBool::new(false),
            #[cfg(feature = "replication")]
            replication_role: AtomicU8::new(0),
            last_command: AtomicUsize::new(usize::MAX),
            tracker: OnceLock::new(),
            pushes: OnceLock::new(),
            wait_state: AtomicU8::new(IDLE),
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
    pub(crate) fn attach_socket(
        &self,
        transport: TcpStream,
        remote: SocketAddr,
        local: SocketAddr,
    ) -> io::Result<()> {
        let mut current = self.socket.lock().unwrap();
        if current.is_some() && !self.closed.load(Ordering::Acquire) {
            return Err(io::Error::other("client socket already registered"));
        }
        *current = Some(transport);
        self.closed.store(false, Ordering::Release);
        let mut fields = self.fields.lock().unwrap();
        fields.remote = Some(remote);
        fields.local = Some(local);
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
        counts: Option<(usize, usize, usize)>,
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
        if let Some(counts) = counts {
            (
                fields.subscriptions,
                fields.pattern_subscriptions,
                fields.shard_subscriptions,
            ) = counts;
        }
    }
    pub(crate) fn access_scope(&self) -> impl Drop + use<> {
        nazo_state::AccessNoTouch::client(self.no_touch.load(Ordering::Relaxed))
    }
    pub(crate) fn bind_notification(&self, wake: &Arc<Wake>, slot: usize) {
        *self.notification.lock().unwrap() = Some((Arc::downgrade(wake), slot));
    }
    pub(crate) fn wait(&self, wake: &Arc<Wake>, slot: usize, cancellable: bool) {
        self.bind_notification(wake, slot);
        self.wait_state.store(
            if cancellable { CANCELLABLE } else { INTERNAL },
            Ordering::Release,
        );
    }
    pub(crate) fn wait_state(&self) -> u8 {
        self.wait_state.load(Ordering::Acquire)
    }
    // A resumed write must own completion before publishing its staged edits.
    // A successful write has already claimed it when the reply is delivered.
    pub(crate) fn claim_wait(&self) -> bool {
        matches!(
            self.wait_state.compare_exchange(
                CANCELLABLE,
                INTERNAL,
                Ordering::AcqRel,
                Ordering::Acquire
            ),
            Ok(_) | Err(INTERNAL)
        )
    }
    pub(crate) fn waiting(&self) -> bool {
        self.wait_state() != IDLE
    }
    pub(crate) fn finish_wait(&self) {
        self.wait_state.store(IDLE, Ordering::Release);
    }
    pub(crate) fn wake(&self) {
        if let Some((wake, slot)) = self.notification.lock().unwrap().as_ref()
            && let Some(wake) = wake.upgrade()
        {
            wake.ready(*slot);
        }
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
        if let Some(registered) = self.registration.get() {
            self.seen.store(
                at.saturating_duration_since(registered.origin)
                    .as_millis()
                    .min(u128::from(u64::MAX)) as u64,
                Ordering::Relaxed,
            );
        }
    }
    // One immutable catalog identity serves CLIENT LIST and diagnostics. Nested
    // commands may differ from the last wire command. Match the entire verb,
    // and always resolve families with their actual subcommand.
    #[inline]
    pub(crate) fn cached_command(&self, verb: &[u8]) -> Option<usize> {
        let index = self.last_command.load(Ordering::Relaxed);
        let entry = crate::commands::metadata::names().get(index)?;
        (!entry.family && entry.lookup.as_bytes().eq_ignore_ascii_case(verb)).then_some(index)
    }

    #[inline]
    pub(crate) fn note_command_id(&self, index: usize) {
        self.last_command.store(index, Ordering::Release);
    }

    #[inline]
    pub(crate) fn note_command(&self, args: Args<'_>) {
        if self.cached_command(args.at(0)).is_none()
            && let Some((index, _)) = crate::commands::metadata::resolve(args)
        {
            self.last_command
                .store(usize::from(index), Ordering::Release);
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
            .registration
            .get()
            .map_or(0, |r| r.origin.elapsed().as_millis() as u64);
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
        if self.waiting() {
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
        let command = crate::commands::metadata::names()
            .get(self.last_command.load(Ordering::Acquire))
            .map_or("NULL", |entry| entry.lookup);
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
    pub(crate) fn bind_modes(&self, modes: &crate::modes::Modes) {
        self.pause.bind_modes(modes);
        self.diagnostics.monitors.bind_modes(modes);
    }
    pub(super) fn register_embedded(&self, record: &Arc<Record>) -> EmbeddedSlot {
        self.register(record);
        EmbeddedSlot {
            clients: self.clients.clone(),
            record: record.clone(),
        }
    }
    pub(super) fn unregister(&self, record: &Arc<Record>) {
        unregister(&self.clients, record);
    }
    pub(crate) fn register(&self, record: &Arc<Record>) {
        pause::init_membarrier();
        let origin = *self.origin.get_or_init(Instant::now);
        let _ = record.registration.set(Registration {
            origin,
            stats: self.diagnostics.clone(),
        });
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
    #[inline]
    pub(crate) fn observe(&self, record: &Record) {
        let tick = self.tick.load(Ordering::Relaxed);
        if record.seen.load(Ordering::Relaxed) != tick {
            record.seen.store(tick, Ordering::Relaxed);
        }
    }
    #[inline]
    pub(crate) fn idle_millis(&self, record: &Record) -> u64 {
        self.tick
            .load(Ordering::Relaxed)
            .saturating_sub(record.seen.load(Ordering::Relaxed))
    }
    pub(crate) fn idle_expired(&self, record: &Record, seconds: u64) -> bool {
        if seconds == 0 || record.waiting() || record.monitor.load(Ordering::Acquire) {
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
            if let Some(kind) = kind
                && !valid_client_type(kind, out)
            {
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
            if let Some(kind) = kind
                && !valid_client_type(kind, out)
            {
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
                UNBLOCK_TIMEOUT
            } else if args.at(3).eq_ignore_ascii_case(b"ERROR") {
                UNBLOCK_ERROR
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
                if record
                    .wait_state
                    .compare_exchange(CANCELLABLE, mode, Ordering::AcqRel, Ordering::Acquire)
                    .is_ok()
                {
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
fn valid_client_type(kind: &[u8], out: &mut Vec<u8>) -> bool {
    if [
        b"normal".as_slice(),
        b"master",
        b"slave",
        b"replica",
        b"pubsub",
    ]
    .iter()
    .any(|name| kind.eq_ignore_ascii_case(name))
    {
        return true;
    }
    resp::error(
        out,
        &format!(
            "-ERR Unknown client type '{}'",
            String::from_utf8_lossy(kind)
        ),
    );
    false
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

#[cfg(test)]
#[path = "../tests/unit/client.rs"]
mod tests;
