//! Time-series topology and bounded, asynchronous shard-local query execution.
#[cfg(all(test, feature = "cluster"))]
#[path = "../tests/support/timeseries_cluster/fence_tests.rs"]
pub(crate) mod fence_tests;
#[cfg(test)]
#[path = "../tests/unit/timeseries_cluster.rs"]
mod tests;
use crate::Transport as TcpStream;
use crate::topology::transport::{exchange, remaining};
pub(crate) use crate::topology::{Shard, Topology};
use crate::{
    acl::Auth,
    client::Record,
    engine::EngineSource,
    resp::{self, Args},
    resp_codec::{Frame, RespVersion},
    session::Waiters,
};
use nazo_state::native::timeseries::Sample;
use std::{
    collections::BTreeMap,
    io,
    net::ToSocketAddrs,
    sync::{Arc, Mutex, OnceLock, Weak, atomic::AtomicUsize},
    time::{Duration, Instant},
};

const QUERY: &[u8] = include_bytes!("timeseries_cluster/query.lua");
const MAX_QUERY_BYTES: usize = 2 * resp::MAX_FRAME;
/// Retained query data is bounded across local rows and all remote batches.
/// Each of the four concurrent decoders has the same independent bound.
#[derive(Default)]
pub(crate) struct QueryBudget(usize);
impl QueryBudget {
    pub(crate) fn charge(&mut self, size: usize) -> io::Result<()> {
        self.0 = self
            .0
            .checked_add(size)
            .filter(|&total| total <= MAX_QUERY_BYTES)
            .ok_or_else(|| error("ERR reply exceeds service limit"))?;
        Ok(())
    }
}
const CONTEXT: &str =
    "Can not run multi sharded command inside a multi exec, lua, or when blocking is not allowed";
const TIMEOUT: &str = "A multi-keys command failed because at least one shard did not reply within the given timeframe.";
const TOPOLOGY: &str = "A multi-shard command failed because the cluster topology has changed";
pub(crate) const PERMISSION: &str = "NOPERM TSDB: current user doesn't have read permission to one or more keys that match the specified filter";
const REMOTE_PERMISSION: &str = "NOPERM Multi-keys command failed. TSDB: current user doesn't have read permission to one or more keys that match the specified filter";
thread_local! { static USER: std::cell::RefCell<Vec<u8>> = std::cell::RefCell::new(b"default".to_vec()); }
thread_local! { static DEADLINE: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) }; }
pub(crate) struct User(Vec<u8>, Option<Instant>);
impl User {
    pub(crate) fn enter(name: &[u8], deadline: Instant) -> Self {
        Self(
            USER.with(|current| current.replace(name.to_vec())),
            DEADLINE.replace(Some(deadline)),
        )
    }
}
impl Drop for User {
    fn drop(&mut self) {
        USER.with(|current| current.replace(std::mem::take(&mut self.0)));
        DEADLINE.set(self.1);
    }
}
#[derive(Clone)]
enum Source {
    Automatic(Option<Vec<u8>>),
    Explicit(Topology),
}
impl Default for Source {
    fn default() -> Self {
        Self::Automatic(None)
    }
}
type Execute = dyn Fn(Task) + Send + Sync;
#[derive(Default)]
pub struct Coordinator {
    source: Mutex<Source>,
    #[cfg(feature = "cluster")]
    cluster: OnceLock<Weak<crate::cluster::Cluster>>,
    settings: OnceLock<Weak<Waiters>>,
    execute: OnceLock<Arc<Execute>>,
    queue: crate::query_queue::Queue<Task>,
    bytes: std::sync::OnceLock<Arc<AtomicUsize>>,
}
struct Task {
    database: u64,
    version: RespVersion,
    auth: Auth,
    client: Weak<Record>,
    reply: Arc<Mutex<Option<Vec<u8>>>>,
    deadline: Instant,
    args: crate::query_queue::QueuedArgs,
}
pub(crate) enum Dispatch {
    Local,
    Embedded(Instant),
    Pending(Pending),
}
pub(crate) struct Pending {
    reply: Arc<Mutex<Option<Vec<u8>>>>,
    deadline: Instant,
}
impl Pending {
    pub(crate) fn deadline(&self) -> Instant {
        self.deadline
    }
    pub(crate) fn poll(&mut self, out: &mut Vec<u8>) -> bool {
        let ready = crate::query_queue::lock_reply(&self.reply).take();
        if let Some(reply) = ready {
            out.extend_from_slice(&reply);
            true
        } else if Instant::now() >= self.deadline {
            resp::error(out, &format!("-{TIMEOUT}"));
            true
        } else {
            false
        }
    }
}
#[derive(Default)]
pub(crate) struct Hit {
    pub(crate) key: Vec<u8>,
    pub(crate) labels: Vec<(Vec<u8>, Vec<u8>)>,
    pub(crate) samples: Vec<Sample>,
    pub(crate) columns: Option<Vec<Vec<Sample>>>,
}
impl Hit {
    pub(crate) fn owned_bytes(&self) -> usize {
        (2 * std::mem::size_of::<Self>()).saturating_add(self.payload_bytes())
    }
    fn payload_bytes(&self) -> usize {
        let mut bytes = self
            .key
            .capacity()
            .saturating_add(self.labels.capacity() * std::mem::size_of::<(Vec<u8>, Vec<u8>)>());
        for (key, value) in &self.labels {
            bytes = bytes
                .saturating_add(key.capacity())
                .saturating_add(value.capacity());
        }
        bytes.saturating_add(self.sample_bytes())
    }
    pub(crate) fn sample_bytes(&self) -> usize {
        let mut bytes = self.samples.capacity() * std::mem::size_of::<Sample>();
        if let Some(columns) = &self.columns {
            bytes = bytes.saturating_add(columns.capacity() * std::mem::size_of::<Vec<Sample>>());
            for column in columns {
                bytes = bytes.saturating_add(column.capacity() * std::mem::size_of::<Sample>());
            }
        }
        bytes
    }
}
pub(crate) struct Row {
    pub(crate) hit: Hit,
    pub(crate) encoded: Option<Vec<u8>>,
    pub(crate) source: Option<Vec<u8>>,
}
impl Row {
    fn owned_bytes(&self) -> usize {
        let mut bytes = (2 * std::mem::size_of::<Self>()).saturating_add(self.hit.payload_bytes());
        for raw in [&self.encoded, &self.source].into_iter().flatten() {
            bytes = bytes.saturating_add(raw.capacity());
        }
        bytes
    }
}
pub(crate) struct Request<'a> {
    pub(crate) database: u64,
    pub(crate) mode: u8,
    pub(crate) multi: bool,
    pub(crate) labels: bool,
    pub(crate) skip_denied: bool,
    pub(crate) filters: &'a [crate::commands::timeseries::Matcher<'a>],
    pub(crate) command: Vec<&'a [u8]>,
}
#[derive(Debug)]
struct ReplyError(String);
impl std::fmt::Display for ReplyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}
impl std::error::Error for ReplyError {}
fn error(text: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, ReplyError(text.into()))
}
pub(crate) fn is_reply(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<ReplyError>())
}
pub(crate) fn permission(distributed: bool) -> io::Error {
    error(if distributed {
        REMOTE_PERMISSION
    } else {
        PERMISSION
    })
}
fn query_deadline() -> Instant {
    DEADLINE
        .get()
        .unwrap_or_else(|| Instant::now() + Duration::from_secs(5))
}
pub(crate) fn check_deadline() -> io::Result<()> {
    if DEADLINE
        .get()
        .is_some_and(|deadline| Instant::now() >= deadline)
    {
        Err(error(TIMEOUT))
    } else {
        Ok(())
    }
}
pub(crate) fn query(name: &[u8]) -> bool {
    crate::session::route::classify(name) == crate::session::route::Route::TimeseriesQuery
}
pub(crate) fn denied_context() -> io::Error {
    error(CONTEXT)
}
impl Coordinator {
    pub(crate) fn check_available(&self) -> io::Result<()> {
        #[cfg(feature = "cluster")]
        if self
            .cluster
            .get()
            .and_then(Weak::upgrade)
            .is_some_and(|cluster| cluster.routing_fenced())
        {
            return Err(error(crate::cluster::CLUSTER_DOWN.trim_start_matches('-')));
        }
        Ok(())
    }
    pub(crate) fn topology(&self) -> io::Result<Topology> {
        match self.source.lock().unwrap().clone() {
            Source::Explicit(topology) => {
                self.check_available()?;
                Ok(topology)
            }
            Source::Automatic(password) => self.automatic_topology(password),
        }
    }
    fn automatic_topology(&self, password: Option<Vec<u8>>) -> io::Result<Topology> {
        #[cfg(feature = "cluster")]
        {
            self.cluster.get().and_then(Weak::upgrade).map_or_else(
                || {
                    Ok(Topology {
                        own: String::new(),
                        shards: Vec::new(),
                    })
                },
                |cluster| {
                    let mut topology = cluster.query_topology().ok_or_else(|| {
                        error(crate::cluster::CLUSTER_DOWN.trim_start_matches('-'))
                    })?;
                    let password = password.unwrap_or_else(|| {
                        self.settings
                            .get()
                            .and_then(Weak::upgrade)
                            .map_or_else(Vec::new, |shared| shared.config.password())
                    });
                    for shard in &mut topology.shards {
                        shard.password.clone_from(&password);
                    }
                    Ok(topology)
                },
            )
        }
        #[cfg(not(feature = "cluster"))]
        {
            let _ = password;
            Ok(Topology {
                own: String::new(),
                shards: Vec::new(),
            })
        }
    }
    fn has_automatic_source(&self) -> bool {
        #[cfg(feature = "cluster")]
        {
            self.cluster.get().and_then(Weak::upgrade).is_some()
        }
        #[cfg(not(feature = "cluster"))]
        {
            false
        }
    }
    pub(crate) fn command(&self, args: Args<'_>, out: &mut Vec<u8>, blocked: Option<&str>) -> bool {
        if args
            .at(0)
            .eq_ignore_ascii_case(b"TIMESERIES.REFRESHCLUSTER")
        {
            if let Some(blocked) = blocked {
                resp::error(out, blocked);
                return true;
            }
            *self.source.lock().unwrap() = Source::default();
            out.extend_from_slice(resp::OK);
            return true;
        }
        if !args.at(0).eq_ignore_ascii_case(b"TIMESERIES.CLUSTERSET") {
            return false;
        }
        let parsed = if args.len() == 1 || args.len() == 3 {
            if args.len() == 3 && !args.at(1).eq_ignore_ascii_case(b"AUTH") {
                Err(error("Could not parse cluster set arguments"))
            } else if !self.has_automatic_source() {
                Err(error("ERRCLUSTER Failed to set cluster topology"))
            } else {
                Ok(Source::Automatic(args.get(2).map(<[u8]>::to_vec)))
            }
        } else {
            parse_topology(args).map(Source::Explicit)
        };
        match parsed {
            Ok(source) => {
                if let Some(blocked) = blocked {
                    resp::error(out, blocked);
                } else {
                    *self.source.lock().unwrap() = source;
                    out.extend_from_slice(resp::OK);
                }
            }
            Err(error) => resp::error(out, &format!("-{error}")),
        }
        true
    }
    pub(crate) fn dispatch(
        &self,
        database: u64,
        version: RespVersion,
        args: Args<'_>,
        auth: Auth,
        client: &Arc<Record>,
    ) -> io::Result<Dispatch> {
        if !query(args.at(0))
            || crate::commands::timeseries::shard_local(args)
            || !self.topology()?.distributed()
        {
            return Ok(Dispatch::Local);
        }
        let deadline = query_deadline();
        let Some(execute) = self.execute.get() else {
            return Ok(Dispatch::Embedded(deadline));
        };
        let reply = Arc::new(Mutex::new(None));
        let queued =
            crate::query_queue::QueuedArgs::capture(args, self.bytes.get_or_init(Arc::default))
                .ok_or_else(|| error("ERR Time-series query queue is full"))?;
        let task = Task {
            database,
            version,
            auth,
            client: Arc::downgrade(client),
            reply: reply.clone(),
            deadline,
            args: queued,
        };
        self.queue.submit(
            task,
            "nazo-ts-query",
            || {
                let execute = execute.clone();
                move |task: Task| {
                    let reply = task.reply.clone();
                    let client = task.client.clone();
                    crate::query_queue::run_worker(
                        || execute(task),
                        client,
                        || {
                            *crate::query_queue::lock_reply(&reply) =
                                Some(b"-ERR Time-series query worker failed\r\n".to_vec());
                        },
                    );
                }
            },
            || error("ERR Time-series query queue is full"),
        )?;
        Ok(Dispatch::Pending(Pending { reply, deadline }))
    }
    pub(crate) fn collect(
        &self,
        topology: &Topology,
        request: &Request<'_>,
        budget: &mut QueryBudget,
    ) -> io::Result<Vec<Row>> {
        if !topology.distributed() {
            return Ok(Vec::new());
        }
        let peers = topology
            .shards
            .iter()
            .filter(|s| s.id != topology.own)
            .collect::<Vec<_>>();
        let deadline = query_deadline();
        let user = USER.with(|current| current.borrow().clone());
        let mut rows = Vec::new();
        // A request has at most four simultaneous connections, independently
        // of shard count. The shared deadline also bounds failed batches.
        for batch in peers.chunks(4) {
            let received = std::thread::scope(|scope| {
                let user = user.as_slice();
                let workers = batch
                    .iter()
                    .map(|peer| scope.spawn(move || collect(peer, request, deadline, user)))
                    .collect::<Vec<_>>();
                workers
                    .into_iter()
                    .map(|worker| {
                        worker.join().unwrap_or_else(|_| {
                            Err(io::Error::other("time-series shard worker panicked"))
                        })
                    })
                    .collect::<Vec<_>>()
            });
            for result in received {
                let batch = result?;
                for row in &batch {
                    budget.charge(row.owned_bytes())?;
                }
                rows.extend(batch);
            }
        }
        if &self.topology()? != topology {
            return Err(error(TOPOLOGY));
        }
        Ok(rows)
    }
}

fn parse_topology(args: Args<'_>) -> io::Result<Topology> {
    let invalid = || error("Could not parse cluster set arguments");
    if args.len() < 10
        || !args.at(1).eq_ignore_ascii_case(b"HASHFUNC")
        || !args.at(3).eq_ignore_ascii_case(b"NUMSLOTS")
        || args.at(4) != b"16384"
        || !args.at(5).eq_ignore_ascii_case(b"MYID")
    {
        return Err(invalid());
    }
    fn identity(raw: &[u8]) -> io::Result<String> {
        if raw.is_empty() || raw.len() > 40 || !raw.iter().all(u8::is_ascii_alphanumeric) {
            return Err(error("Could not parse cluster set arguments"));
        }
        Ok(format!("{:0>40}", std::str::from_utf8(raw).unwrap()))
    }
    let own = identity(args.at(6))?;
    let mut at = 7;
    if args.at(at).eq_ignore_ascii_case(b"HASREPLICATION") {
        at += 1;
    }
    if args
        .get(at)
        .is_none_or(|v| !v.eq_ignore_ascii_case(b"RANGES"))
    {
        return Err(invalid());
    }
    let ranges = crate::commands::integer::<usize>(args.get(at + 1).ok_or_else(invalid)?)?;
    if ranges > 65536 {
        return Err(invalid());
    }
    at += 2;
    let mut shards = BTreeMap::new();
    for _ in 0..ranges {
        if args
            .get(at)
            .is_none_or(|v| !v.eq_ignore_ascii_case(b"SHARD"))
        {
            return Err(invalid());
        }
        let id = identity(args.get(at + 1).ok_or_else(invalid)?)?;
        at += 2;
        if args
            .get(at)
            .is_some_and(|v| v.eq_ignore_ascii_case(b"SLOTRANGE"))
        {
            let min = crate::commands::integer::<u16>(args.get(at + 1).ok_or_else(invalid)?)?;
            let max = crate::commands::integer::<u16>(args.get(at + 2).ok_or_else(invalid)?)?;
            if min > max || max >= 16384 {
                return Err(invalid());
            }
            at += 3;
        }
        if args
            .get(at)
            .is_none_or(|v| !v.eq_ignore_ascii_case(b"ADDR"))
        {
            return Err(invalid());
        }
        let address = args.get(at + 1).ok_or_else(invalid)?;
        let split = address
            .iter()
            .position(|&b| b == b'@')
            .ok_or_else(invalid)?;
        let password = address[..split].to_vec();
        let address = std::str::from_utf8(&address[split + 1..])
            .map_err(|_| invalid())?
            .to_socket_addrs()?
            .next()
            .ok_or_else(invalid)?;
        at += 2;
        if args
            .get(at)
            .is_some_and(|v| v.eq_ignore_ascii_case(b"UNIXADDR"))
        {
            args.get(at + 1).ok_or_else(invalid)?;
            at += 2;
        }
        if args
            .get(at)
            .is_some_and(|v| v.eq_ignore_ascii_case(b"MASTER"))
        {
            at += 1;
            shards.insert(
                id.clone(),
                Shard {
                    id,
                    address,
                    password,
                },
            );
        }
    }
    if at != args.len() {
        return Err(invalid());
    }
    Ok(Topology {
        own,
        shards: shards.into_values().collect(),
    })
}

pub(crate) fn bind<E: EngineSource + Send + Sync + 'static>(
    db: &Arc<E>,
    shared: &Arc<Waiters>,
) -> io::Result<()> {
    #[cfg(feature = "cluster")]
    if let Some(cluster) = &shared.cluster {
        let _ = shared.timeseries.cluster.set(Arc::downgrade(cluster));
    }
    let _ = shared.timeseries.settings.set(Arc::downgrade(shared));
    let db = Arc::downgrade(db);
    let waiters = Arc::downgrade(shared);
    shared
        .timeseries
        .execute
        .set(Arc::new(move |task| {
            let (Some(db), Some(shared), Some(client)) =
                (db.upgrade(), waiters.upgrade(), task.client.upgrade())
            else {
                return;
            };
            if client.closed.load(std::sync::atomic::Ordering::Acquire) {
                return;
            }
            db.with_engine(|db| {
                let _user = User::enter(task.auth.name(), task.deadline);
                let _authority = task.auth.enter();
                let _clock = crate::command_clock::CommandClock::enter();
                let database =
                    crate::database::Database::new(db, task.database).with_waiters(&shared);
                let args = task.args.as_args();
                let _diagnostics = crate::diagnostics::enter(
                    &shared.clients,
                    &client,
                    #[cfg(feature = "cluster")]
                    &shared.cluster,
                );
                let _tracking = shared.tracking.enter(&client, false);
                let observation = crate::diagnostics::Probe::start(args).location(task.database);
                let read = crate::client::tracking::read(args, false);
                let mut out = Vec::new();
                let result = if Instant::now() >= task.deadline {
                    resp::error(&mut out, &format!("-{TIMEOUT}"));
                    Ok(())
                } else {
                    crate::commands::timeseries::multi_query(
                        &database,
                        args,
                        &mut out,
                        task.version,
                    )
                };
                read.finish(result.is_ok());
                if let Err(error) = result {
                    out.clear();
                    resp::error(&mut out, &format!("-ERR {error}"));
                }
                observation.finish(args, &out, 0);
                *crate::query_queue::lock_reply(&task.reply) = Some(out);
                client.wake();
            });
        }))
        .map_err(|_| io::Error::other("time-series query executor already bound"))?;
    Ok(())
}

const LIMIT_ERROR: &str = "ERR Multi-keys reply exceeds protocol limit";

fn accepted(frame: Frame<'_>) -> io::Result<()> {
    match frame {
        Frame::Error(message) => Err(remote_error(message)),
        _ => Ok(()),
    }
}

fn remote_error(message: &[u8]) -> io::Error {
    if let Some(message) = message.strip_prefix(b"NOPERM ") {
        error(format!(
            "NOPERM Multi-keys command failed. {}",
            String::from_utf8_lossy(message)
        ))
    } else {
        error(format!(
            "Multi-keys command failed. {}",
            String::from_utf8_lossy(message)
        ))
    }
}
fn collect(
    peer: &Shard,
    query: &Request<'_>,
    deadline: Instant,
    user: &[u8],
) -> io::Result<Vec<Row>> {
    let run = || -> io::Result<Vec<Row>> {
        let mut socket = TcpStream::connect_timeout(&peer.address, remaining(deadline)?)?;
        socket.set_nodelay(true)?;
        // Each shard connection is fresh. Restore the selected DB before
        // querying it, and negotiate the native path in the same exchange.
        let auth: &[&[u8]] = &[b"AUTH", &peer.password];
        let db = match query.database {
            0 => String::new(),
            id => id.to_string(),
        };
        let select: &[&[u8]] = &[b"SELECT", db.as_bytes()];
        let hello: &[&[u8]] = &[b"HELLO", b"2"];
        let handshake: &[&[&[u8]]] = match (peer.password.is_empty(), query.database) {
            (true, 0) => &[hello],
            (false, 0) => &[auth, hello],
            (true, _) => &[select, hello],
            (false, _) => &[auth, select, hello],
        };
        let native = exchange(
            &mut socket,
            handshake,
            deadline,
            None,
            || error(LIMIT_ERROR),
            accepted,
            |frame, _| {
                if let Frame::Error(message) = frame {
                    return Err(remote_error(message));
                }
                Ok(array(frame)?.as_chunks::<2>().0.iter().any(|pair| {
                    matches!(pair, [Frame::Bulk(b"server"), Frame::Bulk(b"nazo-state")])
                }))
            },
        )?;
        let mode;
        let filters;
        let counts: Vec<String>;
        let mut words: Vec<&[u8]>;
        if native {
            words = match query.mode {
                0 => vec![b"TS.QUERYINDEX"],
                1 => vec![b"TS.MGET"],
                _ => vec![
                    if query.command[0] == b"TS.REVRANGE" {
                        b"TS.MREVRANGE"
                    } else {
                        b"TS.MRANGE"
                    },
                    query.command[1],
                    query.command[2],
                ],
            };
            words.push(b"LOCAL");
            if query.labels {
                words.push(b"WITHLABELS");
            }
            if query.mode != 0 {
                words.extend_from_slice(&query.command[if query.mode == 1 { 1 } else { 3 }..]);
                words.push(b"FILTER");
            }
            words.extend(query.filters.iter().map(|f| f.original));
        } else {
            mode = query.mode.to_string();
            filters = query.filters.len().to_string();
            counts = query
                .filters
                .iter()
                .map(|f| f.values.len().to_string())
                .collect();
            words = vec![
                b"EVAL_RO",
                QUERY,
                b"0",
                mode.as_bytes(),
                filters.as_bytes(),
                if query.labels { b"1" } else { b"0" },
            ];
            for (filter, count) in query.filters.iter().zip(&counts) {
                words.push(filter.label);
                words.push(if filter.negative { b"1" } else { b"0" });
                words.push(count.as_bytes());
                words.extend_from_slice(&filter.values);
            }
            words.extend_from_slice(&query.command);
        }
        let check_access = query.mode != 0 || query.skip_denied;
        // Module callbacks validate the named caller's shard-local key grants.
        // Read those grants and the matching data at one remote transaction
        // boundary; the transport credential itself never grants data access.
        let commands: &[&[&[u8]]] = if check_access {
            &[&[b"MULTI"], &[b"ACL", b"GETUSER", user], &words, &[b"EXEC"]]
        } else {
            &[&words]
        };
        exchange(
            &mut socket,
            commands,
            deadline,
            None,
            || error(LIMIT_ERROR),
            accepted,
            |frame, _| {
                if let Frame::Error(message) = frame {
                    return Err(remote_error(message));
                }
                let (patterns, frame) = if check_access {
                    let mut items = array(frame)?.into_iter();
                    let permissions = items
                        .next()
                        .ok_or_else(|| error("ERR Missing shard permissions"))?;
                    let data = items
                        .next()
                        .ok_or_else(|| error("ERR Missing shard data"))?;
                    if items.next().is_some() {
                        return Err(error("ERR Invalid shard transaction"));
                    }
                    (Some(read_patterns(permissions)?), data)
                } else {
                    (None, frame)
                };
                if let Frame::Error(message) = frame {
                    return Err(remote_error(message));
                }
                let mut rows = parse_rows(frame, query)?;
                if let Some(patterns) = patterns {
                    let allowed = |row: &Row| {
                        patterns.iter().any(|pattern| {
                            crate::commands::scan::member_matches(pattern, &row.hit.key)
                        })
                    };
                    if query.skip_denied {
                        rows.retain(allowed);
                    } else if rows.iter().any(|row| !allowed(row)) {
                        return Err(error(REMOTE_PERMISSION));
                    }
                }
                Ok(rows)
            },
        )
    };
    run().map_err(|e| {
        if matches!(
            e.kind(),
            io::ErrorKind::TimedOut
                | io::ErrorKind::WouldBlock
                | io::ErrorKind::ConnectionRefused
                | io::ErrorKind::UnexpectedEof
                | io::ErrorKind::ConnectionReset
        ) {
            error(TIMEOUT)
        } else {
            e
        }
    })
}
fn read_patterns(frame: Frame<'_>) -> io::Result<Vec<nazo_state::ByteGlob>> {
    if matches!(frame, Frame::NullBulk | Frame::NullArray | Frame::Null) {
        return Err(error(
            "NOPERM Multi-keys command failed. User does not exist on the shard",
        ));
    }
    if let Frame::Error(message) = frame {
        return Err(remote_error(message));
    }
    let fields = array(frame)?;
    if !fields.len().is_multiple_of(2) {
        return Err(error("ERR Invalid shard permissions"));
    }
    let mut patterns = Vec::new();
    let mut fields = fields.into_iter();
    while let Some(name) = fields.next() {
        let value = fields.next().unwrap();
        match bytes(name)? {
            b"keys" => {
                for word in resp::quoted_args(bytes(value)?)? {
                    if let Some(pattern) = word
                        .strip_prefix(b"~")
                        .or_else(|| word.strip_prefix(b"%R~"))
                        .or_else(|| word.strip_prefix(b"%RW~"))
                    {
                        patterns.push(nazo_state::ByteGlob::new(pattern));
                    }
                }
            }
            b"selectors" => {
                for selector in array(value)? {
                    patterns.extend(read_patterns(selector)?);
                }
            }
            _ => {}
        }
    }
    Ok(patterns)
}
fn array(frame: Frame<'_>) -> io::Result<Vec<Frame<'_>>> {
    if let Frame::Array(values) = frame {
        Ok(values)
    } else {
        Err(error("ERR Invalid shard result"))
    }
}
fn bytes(frame: Frame<'_>) -> io::Result<&[u8]> {
    match frame {
        Frame::Bulk(v) | Frame::Simple(v) => Ok(v),
        _ => Err(error("ERR Invalid shard field")),
    }
}
fn pair(frame: Frame<'_>) -> io::Result<(u64, Frame<'_>)> {
    let mut parts = array(frame)?.into_iter();
    let Some(Frame::Integer(timestamp)) = parts.next() else {
        return Err(error("ERR Invalid shard timestamp"));
    };
    let timestamp = u64::try_from(timestamp).map_err(|_| error("ERR Invalid shard timestamp"))?;
    let value = parts
        .next()
        .ok_or_else(|| error("ERR Invalid shard sample"))?;
    if parts.next().is_some() {
        return Err(error("ERR Invalid shard sample"));
    }
    Ok((timestamp, value))
}
fn sample(frame: Frame<'_>) -> io::Result<Sample> {
    let (timestamp, value) = pair(frame)?;
    Ok((timestamp, crate::commands::timeseries::num(bytes(value)?)?))
}
fn parse_rows(frame: Frame<'_>, query: &Request<'_>) -> io::Result<Vec<Row>> {
    let mut rows = Vec::new();
    let mut budget = QueryBudget::default();
    for value in array(frame)? {
        budget.charge(2 * std::mem::size_of::<Row>())?;
        if query.mode == 0
            && !query.labels
            && let Frame::Bulk(key) = value
        {
            budget.charge(key.len())?;
            rows.push(Row {
                hit: Hit {
                    key: key.to_vec(),
                    ..Default::default()
                },
                encoded: None,
                source: None,
            });
            continue;
        }
        let mut values = array(value)?.into_iter();
        let key = bytes(
            values
                .next()
                .ok_or_else(|| error("ERR Missing shard key"))?,
        )?;
        budget.charge(key.len())?;
        let key = key.to_vec();
        let mut labels = Vec::new();
        for label in array(
            values
                .next()
                .ok_or_else(|| error("ERR Missing shard labels"))?,
        )? {
            let mut label = array(label)?.into_iter();
            let name = bytes(
                label
                    .next()
                    .ok_or_else(|| error("ERR Missing shard label"))?,
            )?;
            let value = bytes(
                label
                    .next()
                    .ok_or_else(|| error("ERR Missing shard label value"))?,
            )?;
            if label.next().is_some() {
                return Err(error("ERR Invalid shard label"));
            }
            budget.charge(
                name.len()
                    .saturating_add(value.len())
                    .saturating_add(2 * std::mem::size_of::<(Vec<u8>, Vec<u8>)>()),
            )?;
            labels.push((name.to_vec(), value.to_vec()));
        }
        let data = values
            .next()
            .ok_or_else(|| error("ERR Missing shard samples"))?;
        if let Frame::Bulk(dump) = data {
            // Lua numbers cannot preserve timestamps above 2^53. Only those
            // series take this exact binary fallback; ordinary ranges carry
            // their selected samples and never copy the complete series.
            let encoded = Some(crate::rdb::timeseries_dump(dump)?);
            let source = match values.next() {
                Some(Frame::Bulk(dump)) => Some(crate::rdb::timeseries_dump(dump)?),
                Some(Frame::NullBulk | Frame::NullArray | Frame::Null) | None => None,
                _ => return Err(error("ERR Invalid shard source")),
            };
            for raw in [&encoded, &source].into_iter().flatten() {
                budget.charge(raw.capacity())?;
            }
            if values.next().is_some() {
                return Err(error("ERR Invalid shard row"));
            }
            rows.push(Row {
                hit: Hit {
                    key,
                    labels,
                    ..Default::default()
                },
                encoded,
                source,
            });
            continue;
        }
        if values.next().is_some() {
            return Err(error("ERR Invalid shard row"));
        }
        let mut samples = Vec::new();
        let mut columns = query.multi.then(Vec::new);
        if query.mode == 1 {
            if !matches!(&data, Frame::Array(v) if v.is_empty()) {
                budget.charge(2 * std::mem::size_of::<Sample>())?;
                samples.push(sample(data)?);
            }
        } else if query.mode == 2 {
            for value in array(data)? {
                if let Some(columns) = columns.as_mut() {
                    let mut parts = array(value)?.into_iter();
                    let Some(Frame::Integer(time)) = parts.next() else {
                        return Err(error("ERR Invalid shard timestamp"));
                    };
                    let time =
                        u64::try_from(time).map_err(|_| error("ERR Invalid shard timestamp"))?;
                    let values = parts.collect::<Vec<_>>();
                    if columns.is_empty() {
                        budget.charge(
                            values
                                .len()
                                .saturating_mul(std::mem::size_of::<Vec<Sample>>()),
                        )?;
                        columns.resize_with(values.len(), Vec::new);
                    }
                    if columns.len() != values.len() {
                        return Err(error("ERR Invalid shard sample width"));
                    }
                    for (column, value) in columns.iter_mut().zip(values) {
                        if !matches!(value, Frame::NullBulk | Frame::NullArray | Frame::Null) {
                            budget.charge(2 * std::mem::size_of::<Sample>())?;
                            column.push((time, crate::commands::timeseries::num(bytes(value)?)?));
                        }
                    }
                } else {
                    budget.charge(2 * std::mem::size_of::<Sample>())?;
                    samples.push(sample(value)?);
                }
            }
        }
        rows.push(Row {
            hit: Hit {
                key,
                labels,
                samples,
                columns,
            },
            encoded: None,
            source: None,
        });
    }
    Ok(rows)
}
