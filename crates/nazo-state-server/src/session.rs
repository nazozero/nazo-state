pub(crate) mod controls;
pub(crate) mod dispatch;
pub(crate) mod info;
pub(crate) mod pubsub;
pub(crate) mod route;
pub(crate) mod unified;
use crate::{
    admission::{WakeStream, wake_pair},
    native_io::{RawSocket, raw_socket},
    resp::{self, Args, bulk, error, int},
    resp_codec::RespVersion,
};
use nazo_state::pubsub::{PubSub, Subscription};
use std::{
    collections::BTreeSet,
    io::{self, Read, Write},
    sync::{
        Arc, Mutex,
        atomic::{AtomicI64, Ordering},
    },
};

// Reactor slots are dense indices. The bitmap deduplicates a burst while
// the list keeps draining proportional to the number of notified slots.
#[derive(Default)]
struct ReadySlots {
    list: Vec<usize>,
    bits: Vec<u64>,
}

impl ReadySlots {
    fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    fn extend(&mut self, iter: impl IntoIterator<Item = usize>) {
        for slot in iter {
            let word = slot / 64;
            if word >= self.bits.len() {
                self.bits.resize(word + 1, 0);
            }
            let mask = 1u64 << (slot % 64);
            if (self.bits[word] & mask) == 0 {
                self.bits[word] |= mask;
                self.list.push(slot);
            }
        }
    }

    fn take_into(&mut self, out: &mut Vec<usize>) {
        // All queued slots move together under the wake lock.
        for &slot in &self.list {
            self.bits[slot / 64] = 0;
        }
        out.clear();
        std::mem::swap(&mut self.list, out);
    }
}

pub(super) struct Wake {
    writer: WakeStream,
    slots: Mutex<ReadySlots>,
}

impl Wake {
    pub(super) fn ready(&self, slot: usize) {
        self.ready_iter(std::iter::once(slot));
    }

    pub(super) fn ready_iter(&self, ready_slots: impl IntoIterator<Item = usize>) {
        let mut iter = ready_slots.into_iter().peekable();
        if iter.peek().is_none() {
            return;
        }
        let mut slots = self.slots.lock().unwrap();
        let empty = slots.is_empty();
        slots.extend(iter);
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

pub(super) struct Waiters {
    pub(super) modes: crate::modes::Modes,
    pub(super) embedded_sweep: std::sync::atomic::AtomicU64,
    pub(super) config: crate::config::Config,
    pub(super) memory: crate::memory_controls::Manager,
    #[cfg(feature = "lua")]
    pub(super) scripts: std::sync::LazyLock<Box<crate::scripting::Cache>>,
    #[cfg(feature = "lua")]
    pub(super) deferred: crate::deferred::Coordinator,
    #[cfg(feature = "lua")]
    pub(super) functions: crate::scripting::Functions,
    pub(super) migrations: crate::commands::migrate::Cache,
    pub(super) shutdown: Arc<crate::shutdown::Shutdown>,
    #[cfg(feature = "replication")]
    pub(super) failover: Arc<crate::replication::failover::Failover>,
    #[cfg(feature = "timeseries")]
    pub(super) timeseries: Arc<crate::timeseries_cluster::Coordinator>,
    #[cfg(all(feature = "search", feature = "cluster"))]
    pub(super) search_cluster: std::sync::LazyLock<Box<crate::search_cluster::Coordinator>>,
    pub(super) persistence: Arc<crate::persistence::Persistence>,
    pub(super) clients: crate::client::Registry,
    pub(super) tracking: Arc<crate::client::tracking::Hub>,
    pub(super) acl: crate::acl::Acl,
    pub(super) debugger: crate::debug::Debugger,
    #[cfg(feature = "vector")]
    pub(super) vector_single_threaded: std::sync::atomic::AtomicBool,
    #[cfg(feature = "cluster")]
    pub(super) cluster: Option<Arc<crate::cluster::Cluster>>,
    #[cfg(feature = "sentinel")]
    pub(super) sentinel: Option<Arc<crate::sentinel::Sentinel>>,
    pub(super) shards: PubSub,
    pub(super) channels: PubSub,
    pub(super) server_info: std::sync::OnceLock<(String, u16)>,
    #[cfg(feature = "replication")]
    pub(super) primary: Arc<crate::replication::primary::Primary>,
    #[cfg(feature = "replication")]
    pub(super) follower: Arc<crate::replication::follower::Follower>,
    pub(super) databases: crate::database::DatabaseLimit,

    pub(super) search: crate::search::Catalog,
    pub(super) lists: Arc<crate::blocking_list::Broker>,
    pub(super) streams: Arc<crate::blocking_stream::Broker>,
}

impl Default for Waiters {
    fn default() -> Self {
        let waiters = Self::unbound();
        waiters.bind_modes();
        waiters
    }
}
impl Waiters {
    // TCP installs its optional services before binding their mode flags.
    pub(super) fn unbound() -> Self {
        let memory = crate::memory_controls::Manager::default();
        let mut initial = crate::modes::MEM_UNINIT;
        if memory.enabled() {
            initial |= crate::modes::MEMORY_LIMIT;
        }
        if crate::acl::OPTIONS
            .get()
            .is_some_and(|o| o.password.is_some() || o.file.is_some())
        {
            initial |= crate::modes::ACL_RESTRICTED;
        }
        #[cfg(feature = "sentinel")]
        if crate::sentinel::enabled() {
            initial |= crate::modes::SENTINEL;
        }
        let modes = crate::modes::Modes::new(initial);
        Self {
            modes,
            embedded_sweep: Default::default(),
            config: Default::default(),
            memory,
            migrations: Default::default(),
            #[cfg(feature = "lua")]
            scripts: std::sync::LazyLock::new(Box::default),
            #[cfg(feature = "lua")]
            deferred: Default::default(),
            #[cfg(feature = "lua")]
            functions: Default::default(),
            shutdown: Default::default(),
            #[cfg(feature = "replication")]
            failover: Default::default(),
            #[cfg(feature = "timeseries")]
            timeseries: Default::default(),
            #[cfg(all(feature = "search", feature = "cluster"))]
            search_cluster: std::sync::LazyLock::new(Box::default),
            persistence: Default::default(),
            clients: Default::default(),
            tracking: Default::default(),
            acl: Default::default(),
            debugger: Default::default(),
            #[cfg(feature = "vector")]
            vector_single_threaded: Default::default(),
            #[cfg(feature = "cluster")]
            cluster: None,
            #[cfg(feature = "sentinel")]
            sentinel: None,
            shards: Default::default(),
            channels: Default::default(),
            server_info: Default::default(),
            #[cfg(feature = "replication")]
            primary: Default::default(),
            #[cfg(feature = "replication")]
            follower: Default::default(),
            databases: Default::default(),
            search: Default::default(),
            lists: Default::default(),
            streams: Default::default(),
        }
    }

    pub(crate) fn bind_modes(&self) {
        self.clients.bind_modes(&self.modes);
        self.memory.bind_modes(&self.modes);
        self.tracking.bind_modes(&self.modes);
        self.acl.bind_modes(&self.modes);
        #[cfg(feature = "replication")]
        {
            self.primary.bind_modes(&self.modes);
            self.follower.bind_modes(&self.modes);
        }
        #[cfg(feature = "cluster")]
        if self.cluster.is_some() {
            self.modes
                .set(crate::modes::CLUSTER, std::sync::atomic::Ordering::Release);
        }
        #[cfg(feature = "sentinel")]
        if self.sentinel.is_some() || crate::sentinel::enabled() {
            self.modes
                .set(crate::modes::SENTINEL, std::sync::atomic::Ordering::Release);
        }
    }
    // Replication can exist without Cluster. Its local Search calls retain
    // normal history capture; no distributed owner or RPC inspection is needed.
    #[cfg(feature = "replication")]
    #[inline]
    pub(crate) fn search_unlocked(&self, args: Args<'_>) -> bool {
        #[cfg(all(feature = "search", feature = "cluster"))]
        {
            crate::search_cluster::unlocked(self, args)
        }
        #[cfg(not(all(feature = "search", feature = "cluster")))]
        {
            let _ = args;
            false
        }
    }

    pub(crate) fn role(&self, args: Args<'_>, out: &mut Vec<u8>) {
        #[cfg(feature = "replication")]
        if self.follower.active() {
            self.follower.command(args, out);
            return;
        }
        if args.len() != 1 {
            resp::wrong_arity(out, b"role");
            return;
        }
        #[cfg(feature = "replication")]
        self.primary.role(out);
        #[cfg(not(feature = "replication"))]
        out.extend_from_slice(b"*3\r\n$6\r\nmaster\r\n:0\r\n*0\r\n");
    }

    pub(crate) fn selected_database(&self, raw: &[u8]) -> Result<u64, &'static str> {
        if self.cluster_mode() {
            crate::hash_slot::select_database(raw).map(|()| 0)
        } else {
            self.databases.select(raw)
        }
    }

    #[inline]
    pub(crate) fn cluster_mode(&self) -> bool {
        #[cfg(feature = "cluster")]
        {
            self.cluster.is_some()
        }
        #[cfg(not(feature = "cluster"))]
        {
            false
        }
    }

    #[inline]
    pub(crate) fn search_distributed(&self) -> bool {
        #[cfg(all(feature = "search", feature = "cluster"))]
        {
            self.cluster.is_some() && self.search_cluster.distributed()
        }
        #[cfg(not(all(feature = "search", feature = "cluster")))]
        {
            false
        }
    }

    #[inline]
    pub(crate) fn sentinel_mode(&self) -> bool {
        #[cfg(feature = "sentinel")]
        {
            self.sentinel.is_some()
        }
        #[cfg(not(feature = "sentinel"))]
        {
            false
        }
    }
}

pub(super) enum Blocked {
    #[cfg(feature = "lua")]
    Deferred(crate::deferred::Pending),
    #[cfg(feature = "lua")]
    DeferredBarrier(crate::deferred::Barrier),
    #[cfg(feature = "cluster")]
    Pause(crate::cluster::failover::Pause),
    ClientPause(crate::client::pause::Wait),

    Replicas(crate::acknowledgement::Wait),
    Shutdown(crate::shutdown::Wait),
    #[cfg(feature = "disk")]
    Checkpoint(Arc<std::sync::OnceLock<io::Result<()>>>),
    #[cfg(feature = "timeseries")]
    Timeseries(crate::timeseries_cluster::Pending),
    #[cfg(all(feature = "search", feature = "cluster"))]
    Search(crate::search_cluster::Pending),
    List(crate::blocking_list::Block),
    Stream(crate::blocking_stream::Block),
}

impl Blocked {
    pub(super) fn into_wait(self) -> Box<Waiting> {
        Box::new(Waiting {
            command: self,
            pause: None,
            stats: None,
        })
    }

    fn key_wait(&self) -> Option<bool> {
        match self {
            Self::List(_) => Some(true),
            Self::Stream(wait) => Some(wait.writes()),
            _ => None,
        }
    }
    // Only waits with a fixed nil timeout can finish while PAUSE ALL
    // prevents a final read. TS.READ must flush partial samples on resume.
    fn paused_timeout(&self) -> Option<std::time::Instant> {
        match self {
            Self::List(wait) => wait.deadline,
            Self::Stream(wait) if !wait.is_series() => wait.timeout_deadline(),
            _ => None,
        }
    }
    pub(super) fn postponed(&self) -> bool {
        match self {
            #[cfg(feature = "cluster")]
            Self::Pause(_) => true,
            Self::ClientPause(_) => true,
            #[cfg(feature = "lua")]
            Self::DeferredBarrier(_) => true,
            _ => false,
        }
    }
    pub(super) fn deadline(&self) -> Option<std::time::Instant> {
        match self {
            #[cfg(feature = "cluster")]
            Self::Pause(pause) => Some(pause.deadline()),
            Self::ClientPause(pause) => pause.deadline(),

            Self::Shutdown(_) => None,
            #[cfg(feature = "disk")]
            Self::Checkpoint(_) => None,
            #[cfg(feature = "lua")]
            Self::Deferred(_) | Self::DeferredBarrier(_) => None,
            #[cfg(feature = "timeseries")]
            Self::Timeseries(wait) => Some(wait.deadline()),
            #[cfg(all(feature = "search", feature = "cluster"))]
            Self::Search(wait) => Some(wait.deadline()),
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
        client: &crate::client::Record,
    ) -> io::Result<bool> {
        match self {
            #[cfg(feature = "cluster")]
            Self::Pause(pause) => Ok(pause.poll()),
            Self::ClientPause(pause) => Ok(pause.poll()),

            #[cfg(feature = "lua")]
            Self::Deferred(_) => Err(io::Error::other("deferred session owns its completion")),
            #[cfg(feature = "lua")]
            Self::DeferredBarrier(barrier) => Ok(barrier.poll()),
            Self::Replicas(w) => Ok(w.poll(out)),
            Self::Shutdown(w) => w.poll(out),
            #[cfg(feature = "disk")]
            Self::Checkpoint(done) => {
                match done.get() {
                    None => return Ok(false),
                    Some(Ok(())) => out.extend_from_slice(resp::OK),
                    Some(Err(error)) => {
                        eprintln!("checkpoint: {error}");
                        resp::error(out, "-MISCONF storage operation failed");
                    }
                }
                Ok(true)
            }
            #[cfg(feature = "timeseries")]
            Self::Timeseries(w) => Ok(w.poll(out)),
            #[cfg(all(feature = "search", feature = "cluster"))]
            Self::Search(w) => Ok(w.poll(out)),
            Self::List(w) => w.poll(db, v, out, Some(client)),
            Self::Stream(w) => w.poll(db, v, out, Some(client)),
        }
    }
}

/// A reactor shares one notification descriptor across its connections.
pub(super) struct Delivery<'a> {
    pub(super) waiters: &'a Waiters,
    pub(super) deadlines: BTreeSet<(std::time::Instant, usize)>,
    pipe: Option<(WakeStream, Arc<Wake>)>,
    #[cfg(feature = "lua")]
    subscription_target: Option<(Arc<Wake>, usize)>,
}

impl<'a> Delivery<'a> {
    pub(super) fn new(waiters: &'a Waiters) -> Self {
        Self {
            waiters,
            deadlines: BTreeSet::new(),
            pipe: None,
            #[cfg(feature = "lua")]
            subscription_target: None,
        }
    }

    #[cfg(feature = "lua")]
    pub(super) fn with_subscription_target(mut self, wake: Arc<Wake>, slot: usize) -> Self {
        self.subscription_target = Some((wake, slot));
        self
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
    fn wait_for_notification(&mut self, deadline: Option<std::time::Instant>) -> io::Result<()> {
        let timeout = deadline.map(|at| at.saturating_duration_since(std::time::Instant::now()));
        if timeout.is_some_and(|d| d.is_zero()) {
            return Ok(());
        }
        let (reader, _) = self
            .pipe
            .as_mut()
            .expect("a registered wait has a notifier");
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
    fn subscription_notifier(&mut self, slot: usize) -> io::Result<(Arc<Wake>, usize)> {
        #[cfg(feature = "lua")]
        if let Some((wake, target)) = &self.subscription_target {
            return Ok((wake.clone(), *target));
        }
        Ok((self.notifier()?, slot))
    }

    fn subscriber(&mut self, slot: usize) -> io::Result<Subscription> {
        let (wake, target) = self.subscription_notifier(slot)?;
        Ok(self
            .waiters
            .channels
            .subscriber(resp::MAX_FRAME, move || wake.ready(target)))
    }
    pub(super) fn fd(&self) -> Option<RawSocket> {
        self.pipe.as_ref().map(|(r, _)| raw_socket(r))
    }
    pub(super) fn take_ready_into(&self, out: &mut Vec<usize>) -> io::Result<()> {
        let (r, w) = self.pipe.as_ref().unwrap();
        let mut slots = w.slots.lock().unwrap();
        loop {
            match (&*r).read(&mut [0; 16]) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                // The first slot queues one byte under this lock. No producer
                // can signal again until we transfer the slots below.
                Ok(1) => break,
                Ok(_) => continue,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        slots.take_into(out);
        Ok(())
    }

    pub(super) fn take_ready(&self) -> io::Result<Vec<usize>> {
        let mut out = Vec::new();
        self.take_ready_into(&mut out)?;
        Ok(out)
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
// Created only by a named client, cluster routing options, or replication.
// Plain connections pay for one pointer regardless of the compiled features.
#[derive(Default)]
struct ClientSettings {
    #[cfg(feature = "cluster")]
    asking: bool,
    #[cfg(feature = "cluster")]
    readonly: bool,
    #[cfg(feature = "replication")]
    replica_port: i64,
    #[cfg(feature = "replication")]
    replica_options: crate::replication::primary::Options,
    #[cfg(feature = "replication")]
    replica_ip: Option<Vec<u8>>,
    #[cfg(feature = "replication")]
    detached: bool,
    #[cfg(feature = "replication")]
    write_offset: i64,
    name: Vec<u8>,
}

impl Session {
    #[cfg(feature = "cluster")]
    pub(super) fn asking(&self) -> bool {
        self.settings.as_ref().is_some_and(|s| s.asking)
    }
    #[cfg(feature = "cluster")]
    pub(super) fn readonly(&self) -> bool {
        self.settings.as_ref().is_some_and(|s| s.readonly)
    }
    #[cfg(feature = "cluster")]
    pub(super) fn restore_asking(&mut self, value: bool) {
        if let Some(s) = self.settings.as_mut() {
            s.asking = value;
        }
    }
    #[cfg(feature = "replication")]
    pub(super) fn replica_handshake(
        &self,
    ) -> (i64, crate::replication::primary::Options, Option<Vec<u8>>) {
        self.settings
            .as_ref()
            .map(|s| (s.replica_port, s.replica_options, s.replica_ip.clone()))
            .unwrap_or_default()
    }
}

// The pause token and observation live exactly as long as the blocked
// command. Keep all three in the same allocation, off idle connections.
pub(super) struct Waiting {
    pub(super) command: Blocked,
    pause: Option<crate::client::pause::Wait>,
    stats: Option<crate::diagnostics::Pending>,
}

pub(super) struct Session {
    pub(super) record: Arc<crate::client::Record>,
    pub(super) db: u64,
    id: i64,
    sub: Option<Box<Subscriber>>,
    shard_sub: Option<Box<Subscriber>>,
    transaction: Option<Box<crate::transaction::Transaction>>,
    #[cfg(feature = "lua")]
    pub(super) lua_debugger: crate::scripting::ldb::Mode,
    pub(super) replies: crate::client::ReplyState,
    pub(super) version: RespVersion,
    reply_handled: bool,
    last_client: bool,
    local: bool,
    pub(super) wait: Option<Box<Waiting>>,
    auth: crate::acl::Auth,
    watches: Option<Box<crate::transaction::Watches>>,
    himports: crate::himport::Fieldsets,
    settings: Option<Box<ClientSettings>>,
}

impl Default for Session {
    fn default() -> Self {
        static ID: AtomicI64 = AtomicI64::new(1);
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let record = crate::client::Record::new(id);
        Self::from_record(id, record)
    }
}

impl Session {
    #[cfg(feature = "disk")]
    pub(super) fn disk_rejection(&self, args: Args<'_>) -> Option<&'static str> {
        let verb = args.at(0);
        match route::classify(verb) {
            _ if verb.eq_ignore_ascii_case(b"BLESS")
                || (verb.eq_ignore_ascii_case(b"OBJECT")
                    && args.len() == 3
                    && args.at(1).eq_ignore_ascii_case(b"IDLETIME")) =>
            {
                Some("-ERR command not supported by disk storage")
            }
            #[cfg(feature = "search")]
            route::Route::Search => Some("-ERR command not supported by disk storage"),
            #[cfg(feature = "lua")]
            route::Route::Scripting => Some("-ERR command not supported by disk storage"),
            // Staged values lack resident byte counts. EXEC holds the disk
            // writer guard, so it cannot sample or reclaim the live cache.
            _ if self.transaction.is_some()
                && (verb.eq_ignore_ascii_case(b"INFO")
                    || (verb.eq_ignore_ascii_case(b"MEMORY")
                        && args.get(1).is_some_and(|sub| {
                            sub.eq_ignore_ascii_case(b"PURGE")
                                || sub.eq_ignore_ascii_case(b"STATS")
                                || sub.eq_ignore_ascii_case(b"DOCTOR")
                                || sub.eq_ignore_ascii_case(b"USAGE")
                        }))) =>
            {
                Some("-ERR disk memory statistics and purge are unavailable inside MULTI")
            }
            _ => None,
        }
    }

    fn from_record(id: i64, record: Arc<crate::client::Record>) -> Self {
        Self {
            auth: crate::acl::Auth::new(&record),
            record,
            replies: Default::default(),
            reply_handled: false,
            last_client: false,
            local: true,
            db: 0,
            version: RespVersion::Resp2,
            sub: None,
            shard_sub: None,
            transaction: None,
            #[cfg(feature = "lua")]
            lua_debugger: Default::default(),
            wait: None,
            watches: None,
            himports: Default::default(),
            settings: None,
            id,
        }
    }
}

#[cfg(feature = "lua")]
impl Session {
    /// Cache/catalog edits publish in-process state only after native persistence
    /// has completed. Captured WAL turns can expose changes before that point.
    pub(super) fn requires_strict_commit(&self, args: Args<'_>) -> bool {
        match &self.transaction {
            Some(tx) => args.at(0).eq_ignore_ascii_case(b"EXEC") && tx.requires_strict_commit(),
            None => crate::scripting::FunctionControl::writes(args),
        }
    }

    pub(super) fn deferrable(&self, args: Args<'_>) -> bool {
        let verb = args.at(0);
        if self.lua_debugger != crate::scripting::ldb::Mode::Off {
            return self.requires_strict_commit(args);
        }
        if let Some(transaction) = &self.transaction {
            return verb.eq_ignore_ascii_case(b"EXEC") && transaction.requires_deferred_execution();
        }
        crate::scripting::is_invocation(verb) || crate::scripting::FunctionControl::writes(args)
    }

    pub(super) fn can_run_on_worker(&self, args: Args<'_>) -> bool {
        use route::Route;
        let word = args.at(0);
        let route = route::classify(word);
        if matches!(
            route,
            Route::Native | Route::Transaction | Route::Transfer(_)
        ) {
            return true;
        }
        #[cfg(feature = "search")]
        if matches!(route, Route::Search) {
            return true;
        }
        #[cfg(feature = "timeseries")]
        if matches!(route, Route::TimeseriesQuery) {
            return true;
        }
        false
    }

    /// These operations need the reactor's own transport or can remain
    /// blocked indefinitely. Preserve their frame until deferred activity drains.
    pub(super) fn pure_connection_control(&self, args: Args<'_>) -> bool {
        self.transaction.is_none()
            && (args.at(0).eq_ignore_ascii_case(b"AUTH")
                || args.at(0).eq_ignore_ascii_case(b"HELLO")
                || args.at(0).eq_ignore_ascii_case(b"QUIT"))
    }

    pub(super) fn interrupt_status(&self, args: Args<'_>) -> bool {
        self.transaction.is_none()
            && args.len() == 2
            && args.at(0).eq_ignore_ascii_case(b"FUNCTION")
            && args.at(1).eq_ignore_ascii_case(b"STATS")
    }

    pub(super) fn postpone_during_active(&self, args: Args<'_>) -> bool {
        !self.pure_connection_control(args)
            && !self.interrupt_status(args)
            && self.interrupt_kind(args).is_none()
    }

    pub(super) fn suspend(&mut self) -> Self {
        // Client IDs start at one; zero belongs only to this temporary
        // non-owning session. No extra field on ordinary connections.
        let mut placeholder = Self::from_record(0, self.record.clone());
        placeholder.version = self.version;
        std::mem::replace(self, placeholder)
    }
}
impl Session {
    pub(super) fn detached(&self) -> bool {
        #[cfg(feature = "replication")]
        return self.settings.as_ref().is_some_and(|s| s.detached);
        #[cfg(not(feature = "replication"))]
        false
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        #[cfg(feature = "lua")]
        if self.id == 0 {
            return;
        }
        if self.detached() {
            self.record.forget_tracking();
            return;
        }
        self.record.disconnect();
        self.record.forget_tracking();
    }
}

fn name_ok(s: &[u8]) -> bool {
    s.iter().all(|b| (b'!'..=b'~').contains(b))
}
fn push_header(out: &mut Vec<u8>, ver: RespVersion, n: usize) {
    resp::aggregate_header(
        out,
        if ver == RespVersion::Resp3 {
            b'>'
        } else {
            b'*'
        },
        n,
    );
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
    #[cfg(feature = "replication")]
    pub(super) fn with_record(mut self, record: Arc<crate::client::Record>) -> Self {
        self.id = record.id;
        self.auth = crate::acl::Auth::new(&record);
        self.record = record;
        self
    }
    #[inline(always)]
    pub(super) fn is_fast_plain(&self) -> bool {
        self.transaction.is_none()
            && self.sub.is_none()
            && self.shard_sub.is_none()
            && self.replies.is_default()
            && !self.reply_handled
    }

    pub(super) fn finish_command(&mut self, out: &mut Vec<u8>, start: usize) {
        if !std::mem::take(&mut self.reply_handled) {
            self.replies.filter(out, start);
        }
        self.replies.complete();
        self.record
            .complete_tracking(crate::client::tracking::TrackingCompletion {
                client_command: self.last_client,
                in_multi: self.transaction.is_some(),
            });
    }

    pub(super) fn blocked(&self) -> Option<&Blocked> {
        self.wait.as_ref().map(|state| &state.command)
    }

    pub(super) fn register_wait(
        &mut self,
        delivery: &mut Delivery<'_>,
        slot: usize,
    ) -> io::Result<()> {
        let wait = self.blocked().expect("wait installed before registration");
        let cancellable = wait.key_wait().is_some() || matches!(wait, Blocked::Replicas(_));
        self.record.wait(&delivery.notifier()?, slot, cancellable);
        // The completion can precede notification registration.
        if match wait {
            Blocked::Shutdown(_) => true,
            #[cfg(feature = "disk")]
            Blocked::Checkpoint(done) => done.get().is_some(),
            _ => wait.postponed(),
        } {
            self.record.wake();
        }
        Ok(())
    }
    pub(super) fn wait_in_process(
        &mut self,
        db: &impl crate::engine::Engine,
        delivery: &mut Delivery<'_>,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        while self.poll_wait(db, delivery.waiters, out)?.is_none() {
            delivery.wait_for_notification(self.wait_deadline())?;
        }
        Ok(())
    }

    // Hand the completed command to its owner before the next request can
    // reuse this session. Reply suppression must not hide a failed barrier.
    pub(super) fn poll_wait(
        &mut self,
        db: &impl crate::engine::Engine,
        waiters: &Waiters,
        out: &mut Vec<u8>,
    ) -> io::Result<Option<Box<Waiting>>> {
        let start = out.len();
        let pending = self.wait.as_mut().unwrap().stats.take().map(|stats| {
            let at = stats.resume();
            (stats, at)
        });
        let action = self.record.wait_state();
        let mut ready = self.poll_inner(db, waiters, out, action)?;
        if ready && action == crate::client::CANCELLABLE && !self.record.claim_wait() {
            // A read or timeout lost to UNBLOCK while constructing its reply.
            // Use the same admission and reply rules as an earlier unblock.
            out.truncate(start);
            ready = self.poll_inner(db, waiters, out, self.record.wait_state())?;
        }
        let completed = if ready {
            self.record.finish_wait();
            self.wait.take()
        } else {
            None
        };
        if let Some((mut stats, at)) = pending {
            stats.poll(at, ready.then(|| &out[start..]));
            if !ready {
                self.wait.as_mut().unwrap().stats = Some(stats);
            }
        }
        Ok(completed)
    }

    fn poll_inner(
        &mut self,
        db: &impl crate::engine::Engine,
        waiters: &Waiters,
        out: &mut Vec<u8>,
        action: u8,
    ) -> io::Result<bool> {
        let clients = &waiters.clients;
        #[cfg(feature = "replication")]
        let primary = &waiters.primary;
        if self.record.closed.load(Ordering::Acquire) {
            return Err(io::ErrorKind::NotConnected.into());
        }

        let state = self.wait.as_mut().unwrap();
        let wait = &mut state.command;
        let _admission = if wait.postponed() {
            None
        } else {
            let writes = match action {
                // TS.READ returns the available samples on timeout. It still
                // needs read admission, including during CLIENT PAUSE ALL.
                crate::client::UNBLOCK_TIMEOUT if matches!(wait, Blocked::Stream(w) if w.is_series()) => {
                    Some(false)
                }
                crate::client::UNBLOCK_TIMEOUT | crate::client::UNBLOCK_ERROR => None,
                _ => wait.key_wait(),
            };
            match clients.admit_wait(&self.record, writes) {
                crate::client::pause::Admission::Blocked(pause) => {
                    if wait
                        .paused_timeout()
                        .is_some_and(|at| at <= std::time::Instant::now())
                    {
                        out.extend_from_slice(resp::nil_array(self.version));
                        return Ok(true);
                    }
                    state.pause = Some(pause);
                    return Ok(false);
                }
                activity => Some(activity),
            }
        };
        state.pause = None;
        // A socket can resume on a fresh turn after the original command's
        // thread-local access scope has ended.
        let _access = self.record.access_scope();
        let _tracking = self.record.tracking_scope();
        let ready = if action == crate::client::UNBLOCK_ERROR {
            resp::error(out, "-UNBLOCKED client unblocked via CLIENT UNBLOCK");
            true
        } else if action == crate::client::UNBLOCK_TIMEOUT {
            match wait {
                Blocked::Stream(stream) if stream.is_series() => {
                    stream.timeout(db, self.version, out, &self.record)?
                }
                Blocked::Replicas(wait) => {
                    wait.reply(out);
                    true
                }
                _ => {
                    out.extend_from_slice(resp::nil_array(self.version));
                    true
                }
            }
        } else if wait.key_wait().is_some() {
            #[cfg(feature = "replication")]
            let mut history = primary.lock_if_active();
            #[cfg(feature = "replication")]
            let before = history.as_ref().map(|state| state.offset());
            let result = wait.poll(db, self.version, out, &self.record);
            #[cfg(feature = "replication")]
            if let Some(state) = history.as_mut() {
                let offset = primary.capture(state, db);
                if before != Some(offset) {
                    self.settings.get_or_insert_default().write_offset = offset;
                }
            }
            result?
        } else {
            wait.poll(db, self.version, out, &self.record)?
        };
        #[cfg(all(feature = "search", feature = "cluster"))]
        if ready
            && let Blocked::Search(wait) = &*wait
            && let Some(offset) = wait.offset()
        {
            self.settings.get_or_insert_default().write_offset = offset;
        }
        Ok(ready)
    }
    pub(super) fn wait_deadline(&self) -> Option<std::time::Instant> {
        let state = self.wait.as_ref()?;
        let wait = &state.command;
        if let Some(pause) = &state.pause {
            match (pause.deadline(), wait.paused_timeout()) {
                (Some(left), Some(right)) => Some(left.min(right)),
                (left, right) => left.or(right),
            }
        } else {
            wait.deadline()
        }
    }
    fn sync_record(&self) {
        self.record.state(
            self.settings
                .as_ref()
                .map_or(&[][..], |s| s.name.as_slice()),
            self.auth.name(),
            self.db,
            self.version,
            Some((
                self.sub
                    .as_ref()
                    .map_or(0, |sub| sub.inbox.channels().len()),
                self.sub
                    .as_ref()
                    .map_or(0, |sub| sub.inbox.patterns().len()),
                self.shard_sub
                    .as_ref()
                    .map_or(0, |sub| sub.inbox.channels().len()),
            )),
        );
    }
    fn controls(&mut self) -> controls::Controls<'_> {
        controls::Controls {
            auth: &mut self.auth,
            settings: &mut self.settings,
            version: &mut self.version,
            record: &self.record,
        }
    }
    #[cfg(feature = "replication")]
    pub(super) fn detach_replica(&mut self, waiters: &Waiters) {
        self.settings.get_or_insert_default().detached = true;
        self.record.forget_tracking();
        waiters.clients.diagnostics.monitors.disable(&self.record);
        self.sub = None;
        self.shard_sub = None;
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
        self.record.note_command(args);
        #[cfg(feature = "sentinel")]
        if crate::sentinel::enabled() && crate::commands::metadata::resolve(args).is_none() {
            resp::unknown_command(out, args);
            return false;
        }
        self.last_client = args.at(0).eq_ignore_ascii_case(b"CLIENT");
        self.auth.set_client_id(self.id);
        self.auth.authorize(acl, args, out) && self.subscribed_admission(args, out)
    }
    pub(super) fn authority_scope(&self) -> Option<crate::acl::Current> {
        self.auth.enter()
    }
    pub(super) fn with_local(mut self, local: bool) -> Self {
        self.local = local;
        self
    }
    fn reset(&mut self, waiters: &Waiters, args: Args<'_>, out: &mut Vec<u8>) {
        if args.len() != 1 {
            resp::wrong_arity(out, args.at(0));
            return;
        }
        #[cfg(feature = "lua")]
        {
            self.lua_debugger = Default::default();
        }
        self.record.forget_tracking();
        waiters.clients.diagnostics.monitors.disable(&self.record);
        self.record.reset_options();
        self.auth.reset(&waiters.acl);
        self.replies.reset();
        self.db = 0;
        self.version = RespVersion::Resp2;
        self.sub = None;
        self.shard_sub = None;
        self.transaction = None;
        self.watches = None;
        self.himports = Default::default();
        if let Some(settings) = self.settings.as_mut() {
            #[cfg(feature = "cluster")]
            {
                settings.asking = false;
                settings.readonly = false;
            }
            settings.name.clear();
        }
        self.sync_record();
        out.extend_from_slice(b"+RESET\r\n");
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
        let tracking = self.record.drain_pushes(out);
        Ok(normal || shards || tracking)
    }

    #[inline]
    pub(super) fn poison(&mut self) {
        if let Some(tx) = self.transaction.as_mut() {
            tx.poison();
        }
    }
    #[cfg(feature = "cluster")]
    pub(crate) fn route_keys<'a>(&'a self, args: Args<'a>) -> crate::cluster::RouteKeys<'a> {
        if args.at(0).eq_ignore_ascii_case(b"EXEC")
            && args.len() == 1
            && let Some(transaction) = &self.transaction
        {
            return transaction.route_keys();
        }
        crate::cluster::RouteKeys::command(args)
    }
    #[cfg(feature = "cluster")]
    pub(crate) fn reject_routing(&mut self, exec: bool) {
        if exec {
            self.transaction = None;
            self.watches = None;
        } else {
            self.poison();
        }
    }

    #[cfg(feature = "replication")]
    pub(super) fn can_sync(&self) -> bool {
        self.transaction.is_none() && (self.sub.is_none() && self.shard_sub.is_none())
    }
    #[cfg(feature = "cluster")]
    pub(super) fn may_write(&self, args: Args<'_>) -> bool {
        let args = if self.auth.internal() {
            search_operation_args(args)
        } else {
            args
        };
        if let Some(transaction) = &self.transaction {
            args.at(0).eq_ignore_ascii_case(b"EXEC") && transaction.writes()
        } else {
            crate::commands::replica_write(args)
        }
    }
    pub(super) fn deny_oom(
        &self,
        #[cfg_attr(not(feature = "lua"), allow(unused_variables))] db: &impl crate::engine::Engine,
        #[cfg_attr(not(feature = "lua"), allow(unused_variables))] waiters: &Waiters,
        args: Args<'_>,
    ) -> io::Result<bool> {
        #[cfg(feature = "cluster")]
        let args = if self.auth.internal() {
            search_operation_args(args)
        } else {
            args
        };
        if args.at(0).eq_ignore_ascii_case(b"EXEC") && args.len() == 1 {
            if let Some(tx) = self.transaction.as_ref() {
                return tx.deny_oom(db, waiters);
            }
            return Ok(false);
        }
        let denied = crate::commands::metadata::resolve(args).is_some_and(|(_, row)| row.deny_oom);
        #[cfg(feature = "lua")]
        if !denied {
            return crate::scripting::command_denies_oom(db, waiters, args);
        }
        Ok(denied)
    }
    pub(super) fn reject_oom(&mut self, args: Args<'_>, out: &mut Vec<u8>) {
        if args.at(0).eq_ignore_ascii_case(b"EXEC") && self.transaction.is_some() {
            self.transaction = None;
            self.watches = None;
            resp::error(
                out,
                "-EXECABORT Transaction discarded because of: OOM command not allowed when used memory > 'maxmemory'.",
            );
        } else {
            self.poison();
            resp::error(
                out,
                "-OOM command not allowed when used memory > 'maxmemory'.",
            );
        }
    }
    pub(super) fn pause_barrier(&self, args: Args<'_>) -> crate::client::pause::Barrier {
        use crate::client::pause::Barrier;
        if let Some(transaction) = &self.transaction {
            if !args.at(0).eq_ignore_ascii_case(b"EXEC") {
                return Barrier::None;
            }

            return if transaction.controls_pause() {
                Barrier::Pause
            } else {
                Barrier::None
            };
        }

        // Outside MULTI the shortest transition command is CLIENT.
        if args.at(0).len() < 6 {
            return Barrier::None;
        }
        if crate::client::pause::control(args) {
            return if args.len() == 2 && args.at(1).eq_ignore_ascii_case(b"UNPAUSE") {
                Barrier::Resume
            } else {
                Barrier::Pause
            };
        }
        if crate::hash_slot::changes_slots(args)
            || crate::client::pause::changes_replication_role(args.at(0))
            || args.len() == 1 && args.at(0).eq_ignore_ascii_case(b"MONITOR")
        {
            Barrier::Pause
        } else {
            Barrier::None
        }
    }
    pub(super) fn pause_classification(
        &self,
        args: Args<'_>,
    ) -> Option<crate::client::pause::Classification> {
        #[cfg(feature = "cluster")]
        let args = if self.auth.internal() {
            search_operation_args(args)
        } else {
            args
        };
        let (_, metadata) = crate::commands::metadata::resolve(args)?;
        if !metadata.accepts_arity(args.len()) {
            return None;
        }
        if metadata.family && !metadata.lookup.contains('|') {
            return None;
        }
        Some(crate::client::pause::Classification {
            writes: if args.at(0).eq_ignore_ascii_case(b"EXEC") {
                self.transaction.as_ref().is_some_and(|tx| tx.writes())
            } else {
                metadata.writes
            },
            allow_busy: metadata.allow_busy,
        })
    }
    /// Every data command received from a primary uses the same physical-row
    /// view as its MULTI form. Local deadlines must not erase its predecessor;
    /// the primary's later DEL/HDEL is authoritative.
    #[cfg(feature = "replication")]
    pub(super) fn replay_command<E: crate::engine::Engine>(
        &mut self,
        db: &E,
        args: Args<'_>,
        out: &mut Vec<u8>,
        delivery: &mut Delivery<'_>,
    ) -> io::Result<()> {
        debug_assert!(crate::replay::replaying());
        debug_assert!(self.transaction.is_none());
        let mut transaction = crate::transaction::Transaction::default();
        transaction.queue(args, out);
        if out.as_slice() != b"+QUEUED\r\n" {
            return Ok(());
        }
        out.clear();
        let waiters = delivery.waiters;
        let mut subscriptions = pubsub::Context::new(
            &mut self.sub,
            &mut self.shard_sub,
            self.version,
            delivery,
            0,
        );
        transaction.execute(
            db,
            &mut self.db,
            &mut self.himports,
            &mut self.replies,
            &mut controls::Controls {
                auth: &mut self.auth,
                settings: &mut self.settings,
                version: &mut self.version,
                record: &self.record,
            },
            None,
            waiters,
            &mut subscriptions,
            out,
        )
    }

    #[cfg(any(feature = "lua", feature = "replication"))]
    pub(crate) fn has_transaction(&self) -> bool {
        self.transaction.is_some()
    }

    #[cfg(feature = "lua")]
    pub(super) fn interrupt_kind(
        &self,
        args: Args<'_>,
    ) -> Option<crate::scripting::interrupt::Kind> {
        if self.transaction.is_some()
            || args.len() != 2
            || !args.at(1).eq_ignore_ascii_case(b"KILL")
        {
            return None;
        }
        use crate::scripting::interrupt::Kind;
        if args.at(0).eq_ignore_ascii_case(b"SCRIPT") {
            Some(Kind::Eval)
        } else if args.at(0).eq_ignore_ascii_case(b"FUNCTION") {
            Some(Kind::Function)
        } else {
            None
        }
    }

    pub(super) fn transaction<E: crate::engine::Engine>(
        &mut self,
        db: &E,
        args: Args<'_>,
        out: &mut Vec<u8>,
        delivery: &mut Delivery<'_>,
        slot: usize,
        #[cfg_attr(not(feature = "lua"), allow(unused_variables))] cluster_routed: bool,
    ) -> Option<io::Result<()>> {
        let waiters = delivery.waiters;
        if !db.atomic_commands() {
            return None;
        }
        let verb = args.at(0);
        let buffered = self.transaction.is_some();
        #[cfg(feature = "lua")]
        if buffered && route::classify(verb) == route::Route::Scripting {
            let reason = if crate::scripting::is_eval(verb) {
                crate::scripting::unavailable_for_queued_eval(
                    waiters,
                    cluster_routed && self.db == 0,
                )
            } else if crate::scripting::is_fcall(verb)
                || crate::scripting::FunctionControl::parse(args).is_some()
            {
                crate::scripting::unavailable_for_function(
                    waiters,
                    args,
                    cluster_routed && self.db == 0,
                )
            } else if let Some(control) = crate::scripting::Control::parse(args) {
                if control.writes() {
                    crate::scripting::unavailable(waiters)
                } else {
                    None
                }
            } else {
                Some("-ERR scripting inside MULTI is not supported for this command")
            };
            if let Some(reason) = reason {
                self.poison();
                error(out, reason);
                return Some(Ok(()));
            }
        }
        if verb.eq_ignore_ascii_case(b"QUIT") {
            self.transaction = None;
            self.watches = None;
            return None;
        }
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
            self.reset(waiters, args, out);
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
                out.extend_from_slice(resp::OK);
            }
        } else if is(b"EXEC") || is(b"DISCARD") {
            if args.len() != 1 {
                resp::wrong_arity(out, verb);
            } else if let Some(mut transaction) = self.transaction.take() {
                transaction.set_client(
                    self.record.clone(),
                    #[cfg(feature = "replication")]
                    self.settings.as_ref().map_or(0, |s| s.write_offset),
                );
                let watches = self.watches.take();
                if is(b"EXEC") {
                    #[cfg(feature = "lua")]
                    transaction.admit_cluster_lua(cluster_routed && self.db == 0);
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
                        &mut controls::Controls {
                            auth: &mut self.auth,
                            settings: &mut self.settings,
                            version: &mut self.version,
                            record: &self.record,
                        },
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
            if args.at(0).eq_ignore_ascii_case(b"CLIENT")
                && args
                    .get(1)
                    .is_some_and(|sub| sub.eq_ignore_ascii_case(b"TRACKING"))
                && args
                    .get(2)
                    .is_some_and(|mode| mode.eq_ignore_ascii_case(b"ON"))
                && let Err(error) = transaction.prepare_tracking(&waiters.tracking, db)
            {
                return Some(Err(error));
            }
            transaction.queue(args, out);
        } else {
            return None;
        }
        Some(Ok(()))
    }

    #[cfg(feature = "replication")]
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
        cluster_routed: bool,
    ) -> io::Result<bool> {
        let read = crate::client::tracking::read(a, false);
        #[cfg(not(feature = "search"))]
        let start = out.len();
        let result = self.control_inner(db, a, out, delivery, slot, cluster_routed);
        #[cfg(not(feature = "search"))]
        let result = crate::indexing::reply(result, out, start, true);
        read.finish(result.as_ref().is_ok_and(|handled| *handled));
        result
    }
    fn control_inner<E: crate::engine::Engine>(
        &mut self,
        db: &E,
        a: Args<'_>,
        out: &mut Vec<u8>,
        delivery: &mut Delivery<'_>,
        slot: usize,
        #[cfg_attr(not(feature = "lua"), allow(unused_variables))] cluster_routed: bool,
    ) -> io::Result<bool> {
        use route::Route;
        if self.version == RespVersion::Resp2
            && a.at(0).eq_ignore_ascii_case(b"PING")
            && self.subscribed()
        {
            pubsub::ping(a, out);
            return Ok(true);
        }
        match route::classify(a.at(0)) {
            Route::Native | Route::Transaction => Ok(false),
            #[cfg(feature = "lua")]
            Route::Scripting => {
                crate::scripting::dispatch(
                    db,
                    self.db,
                    delivery.waiters,
                    self.version,
                    a,
                    out,
                    cluster_routed,
                )?;
                Ok(true)
            }
            #[cfg(all(feature = "search", feature = "cluster"))]
            Route::LocalCatalog => {
                if !self.auth.internal() {
                    resp::unknown_command(out, a);
                } else if let Some(args) = crate::search_cluster::local_args(a) {
                    crate::search_cluster::local(db, self.db, args, delivery.waiters, out)?;
                } else {
                    resp::error(out, "-ERR invalid Search shard command");
                }
                Ok(true)
            }
            #[cfg(all(feature = "search", feature = "cluster"))]
            Route::LocalQuery => {
                if !self.auth.internal() {
                    resp::unknown_command(out, a);
                } else if let Some((version, milliseconds, args)) =
                    crate::search_cluster::query::local_args(a)
                {
                    crate::search_cluster::query::local(
                        db,
                        self.db,
                        args,
                        version,
                        milliseconds,
                        delivery.waiters,
                        out,
                    )?;
                } else {
                    resp::error(out, "-ERR invalid Search shard query");
                }
                Ok(true)
            }
            #[cfg(feature = "search")]
            Route::Search => {
                #[cfg(all(feature = "search", feature = "cluster"))]
                if delivery.waiters.cluster.is_some() && crate::search_cluster::command(a.at(0)) {
                    match delivery.waiters.search_cluster.dispatch(
                        a,
                        self.auth.clone(),
                        self.version,
                        &self.record,
                    ) {
                        Ok(Some(wait)) => {
                            self.wait = Some(Blocked::Search(wait).into_wait());
                            return Ok(true);
                        }
                        Ok(None) => {}
                        Err(error) => {
                            resp::error(out, &format!("-ERR {error}"));
                            return Ok(true);
                        }
                    }
                }
                crate::search::run(
                    db,
                    nazo_state::DatabaseId(self.db),
                    a,
                    self.version,
                    &delivery.waiters.search,
                    out,
                    #[cfg(feature = "replication")]
                    &delivery.waiters.primary,
                )
            }
            Route::Shutdown => {
                if let Some(wait) = delivery
                    .waiters
                    .shutdown
                    .command(delivery.waiters, a, out)?
                {
                    self.wait = Some(Blocked::Shutdown(wait).into_wait());
                }
                Ok(true)
            }
            #[cfg(feature = "replication")]
            Route::Failover => {
                delivery
                    .waiters
                    .failover
                    .command(delivery.waiters, a, out)?;
                Ok(true)
            }
            #[cfg(all(feature = "search", feature = "cluster"))]
            Route::SearchInfo => {
                if let Some(cluster) = &delivery.waiters.cluster {
                    cluster.search_info(out, self.version);
                    return Ok(true);
                }
                resp::error(out, "-ERR This instance has cluster support disabled");
                Ok(true)
            }
            #[cfg(all(feature = "search", feature = "cluster"))]
            Route::SearchRefresh => {
                if delivery.waiters.cluster_mode() {
                    // The native coordinator has no cached topology to invalidate.
                    out.extend_from_slice(resp::OK);
                } else {
                    resp::error(out, "-ERR This instance has cluster support disabled");
                }
                Ok(true)
            }
            #[cfg(feature = "timeseries")]
            Route::TimeseriesTopology => Ok(delivery.waiters.timeseries.command(a, out, None)),
            #[cfg(feature = "timeseries")]
            Route::TimeseriesQuery => {
                use crate::timeseries_cluster::{Dispatch, User};
                match delivery.waiters.timeseries.dispatch(
                    self.db,
                    self.version,
                    a,
                    self.auth.clone(),
                    &self.record,
                ) {
                    Ok(Dispatch::Pending(wait)) => {
                        self.wait = Some(Blocked::Timeseries(wait).into_wait());
                        return Ok(true);
                    }
                    Ok(Dispatch::Embedded(deadline)) => {
                        // Embedded sessions have no background executor. Their
                        // synchronous shard reads need the same caller identity
                        // and whole-request deadline as a dispatched task.
                        let _user = User::enter(self.auth.name(), deadline);
                        let store = crate::database::Database::new(db, self.db)
                            .with_waiters(delivery.waiters);
                        crate::commands::timeseries::multi_query(&store, a, out, self.version)?;
                        return Ok(true);
                    }
                    Ok(Dispatch::Local) => {}
                    Err(error) => {
                        resp::error(out, &format!("-{error}"));
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Route::Diagnostics => Ok(delivery.waiters.clients.diagnostics.command(
                a,
                self.version,
                #[cfg(feature = "cluster")]
                delivery.waiters.cluster.as_deref(),
                out,
            )),
            Route::Persistence => delivery
                .waiters
                .persistence
                .command(db, a, self.version, out),
            Route::Config => {
                delivery
                    .waiters
                    .config
                    .command(db, delivery.waiters, a, self.version, out)
            }
            Route::Client => {
                if delivery.waiters.clients.pause_command(db, a, out) {
                    return Ok(true);
                }
                self.sync_record();
                if delivery.waiters.tracking.command(
                    db,
                    &delivery.waiters.clients,
                    &self.record,
                    a,
                    out,
                )? {
                    return Ok(true);
                }
                if delivery.waiters.clients.command(&self.record, a, out) {
                    return Ok(true);
                }
                let database = self.db;
                if self
                    .controls()
                    .command(db, database, delivery.waiters, a, out)?
                {
                    return Ok(true);
                }
                self.command(a, out, delivery, slot)
            }
            Route::Acl => {
                if a.get(1).is_some_and(|sub| {
                    [b"SETUSER".as_slice(), b"DELUSER", b"LOAD"]
                        .iter()
                        .any(|name| sub.eq_ignore_ascii_case(name))
                }) {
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
                let database = self.db;
                self.controls()
                    .command(db, database, delivery.waiters, a, out)
            }
            Route::Controls => {
                let database = self.db;
                self.controls()
                    .command(db, database, delivery.waiters, a, out)
            }
            Route::Debug => Ok(crate::debug::command(
                db,
                self.local,
                a,
                delivery.waiters,
                out,
            )),
            Route::Info => {
                info::run(db, delivery.waiters, a, self.version, out)?;
                Ok(true)
            }
            Route::Role => {
                #[cfg(feature = "sentinel")]
                if let Some(sentinel) = &delivery.waiters.sentinel {
                    return Ok(sentinel.command(a, self.version, out));
                }
                delivery.waiters.role(a, out);
                Ok(true)
            }
            #[cfg(feature = "replication")]
            Route::Follower => Ok(delivery.waiters.follower.command(a, out)),
            #[cfg(feature = "sentinel")]
            Route::Sentinel => Ok(delivery
                .waiters
                .sentinel
                .as_ref()
                .is_some_and(|sentinel| sentinel.command(a, self.version, out))),
            Route::Connection => {
                // Sentinel owns PUBLISH's HELLO-channel restriction; normal
                // publishing keeps the connection's ordinary Pub/Sub path.
                #[cfg(feature = "sentinel")]
                if a.at(0).eq_ignore_ascii_case(b"PUBLISH")
                    && let Some(sentinel) = &delivery.waiters.sentinel
                {
                    return Ok(sentinel.command(a, self.version, out));
                }
                self.command(a, out, delivery, slot)
            }
            Route::Himport => {
                self.himports
                    .execute(&crate::database::Database::new(db, self.db), a, out)
            }
            Route::Transfer(kind) => {
                crate::transfer::run(db, self.db, kind, a, out, delivery.waiters)
            }

            Route::BlockingList => self.blocking_list(db, a, out, delivery, slot),
            Route::Blocking => self.blocking_command(db, a, out, delivery, slot),
        }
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
        if crate::acknowledgement::is_wait(word) {
            if let Some(wait) = crate::acknowledgement::wait(
                a,
                true,
                #[cfg(feature = "replication")]
                delivery.waiters.primary.clone(),
                #[cfg(feature = "replication")]
                self.settings.as_ref().map_or(0, |s| s.write_offset),
                out,
            ) {
                self.wait = Some(Blocked::Replicas(wait).into_wait());
            }
            return Ok(true);
        }
        if word.eq_ignore_ascii_case(b"XREADGROUP") || word.eq_ignore_ascii_case(b"XREAD") {
            return self.blocking_stream(db, a, out, delivery, slot);
        }
        #[cfg(feature = "timeseries")]
        if word.eq_ignore_ascii_case(b"TS.READ") && crate::commands::timeseries::Read::blocking(a) {
            let request = match crate::commands::timeseries::Read::parse(a) {
                Ok(r) => r,
                Err(e) => {
                    crate::commands::native_error(out, &e);
                    return Ok(true);
                }
            };
            let block = match crate::blocking_stream::Block::timeseries(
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
            return self.start_stream_wait(db, block, out);
        }
        Ok(false)
    }

    fn blocking_list<E: crate::engine::Engine>(
        &mut self,
        db: &E,
        a: Args<'_>,
        out: &mut Vec<u8>,
        delivery: &mut Delivery<'_>,
        slot: usize,
    ) -> io::Result<bool> {
        let word = a.at(0);
        if !crate::blocking_list::valid_arity(a) {
            resp::wrong_arity(out, word);
            return Ok(true);
        }
        if !db.atomic_commands() {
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
        if !wait.poll(db, self.version, out, None)? {
            self.wait = Some(Blocked::List(wait).into_wait());
        }
        Ok(true)
    }

    #[inline]
    fn start_stream_wait(
        &mut self,
        db: &impl crate::engine::Engine,
        mut block: crate::blocking_stream::Block,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        if !block.poll(db, self.version, out, None)? {
            self.wait = Some(Blocked::Stream(block).into_wait());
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
        // Names and IDs can themselves be BLOCK. Only the canonical request
        // parser decides whether a candidate actually requests a wait.
        if args.tail(1).any(|word| word.eq_ignore_ascii_case(b"BLOCK")) {
            let database = nazo_state::DatabaseId(self.db);
            let wait = if plain {
                let request = match crate::commands::PlainRead::parse(args) {
                    Ok(r) => r,
                    Err(e) => {
                        crate::commands::native_error(out, &e);
                        return Ok(true);
                    }
                };
                if request.block.is_none() {
                    return Ok(false);
                }
                if !db.atomic_commands() {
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
                if request.block.is_none() || request.has_history() {
                    return Ok(false);
                }
                if !db.atomic_commands() {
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
            return self.start_stream_wait(db, wait, out);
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
        if is(b"MONITOR") {
            if a.len() != 1 {
                resp::wrong_arity(out, b"monitor");
            } else if !self
                .record
                .monitor
                .load(std::sync::atomic::Ordering::Acquire)
            {
                let wake = delivery.notifier()?;
                self.record.bind_notification(&wake, slot);
                if delivery
                    .waiters
                    .clients
                    .diagnostics
                    .monitors
                    .enable(&self.record)
                {
                    out.extend_from_slice(resp::OK);
                }
            }
            return Ok(true);
        }
        if is(b"RESET") {
            self.reset(delivery.waiters, a, out);
            return Ok(true);
        }
        if self.replies.command(a, out) {
            return Ok(true);
        }
        if is(b"SELECT") {
            if a.len() != 2 {
                error(out, "-ERR wrong number of arguments for 'select' command");
            } else {
                match delivery.waiters.selected_database(a.at(1)) {
                    Ok(index) => {
                        self.db = index;
                        out.extend_from_slice(resp::OK);
                    }
                    Err(message) => error(out, message),
                }
            }
        } else {
            return self.pubsub(a, out, delivery, slot);
        }
        self.sync_record();
        Ok(true)
    }
}

#[cfg(feature = "cluster")]
#[inline]
fn search_operation_args<'a>(args: Args<'a>) -> Args<'a> {
    #[cfg(all(feature = "search", feature = "cluster"))]
    {
        crate::search_cluster::operation_args(args).unwrap_or(args)
    }
    #[cfg(not(all(feature = "search", feature = "cluster")))]
    {
        args
    }
}

#[cfg(test)]
#[path = "../tests/unit/session/settings.rs"]
mod settings_tests;

#[cfg(test)]
#[path = "../tests/unit/session/wait.rs"]
mod wait_tests;

#[cfg(test)]
#[path = "../tests/unit/session/wake.rs"]
mod wake_tests;
