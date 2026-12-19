//! Bounded server-side Search coordination. Every shard uses its ordinary
//! native catalog commit; a failed fan-out does not roll back committed shards.
//! Native response shapes remain shared; coordination owners require Cluster.
pub(crate) mod query;
pub(crate) mod transport;
#[cfg(feature = "cluster")]
pub(crate) use crate::topology::{Shard, Topology};
#[cfg(feature = "cluster")]
use crate::{
    acl::Auth,
    client::Record,
    engine::{Engine, EngineSource},
    resp::{self, Args},
    resp_codec::{self, Frame, RespVersion},
    session::Waiters,
};
#[cfg(feature = "cluster")]
use std::{
    io,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, SyncSender},
    },
    time::{Duration, Instant},
};

#[cfg(feature = "cluster")]
const LOCAL: &[u8] = b"_FT._LOCAL";
#[cfg(feature = "cluster")]
const MAX_PENDING_BYTES: usize = 2 * resp::MAX_FRAME;
#[cfg(feature = "cluster")]
const DEADLINE: Duration = Duration::from_secs(5);
#[cfg(feature = "cluster")]
const TIMEOUT: &str = "-SEARCH_TIMEOUT Timeout limit was reached";
#[cfg(feature = "cluster")]
const PERMISSION: &str = "-NOPERM User does not have the required permissions to query the index";

pub(crate) fn catalog_command(name: &[u8]) -> bool {
    if !name
        .get(..3)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"FT."))
    {
        return false;
    }
    [
        b"FT.CREATE".as_slice(),
        b"FT.ALTER",
        b"FT.DROPINDEX",
        b"FT.DROP",
        b"FT.ALIASADD",
        b"FT.ALIASUPDATE",
        b"FT.ALIASDEL",
        b"FT.SYNUPDATE",
    ]
    .iter()
    .any(|command| name.eq_ignore_ascii_case(command))
}

#[cfg(feature = "cluster")]
pub(crate) fn command(name: &[u8]) -> bool {
    catalog_command(name) || query::command(name)
}

/// The ordinary Session admission checks the underlying operation, rather
/// than the transport envelope. Only an authenticated internal caller uses it.
#[cfg(feature = "cluster")]
pub(crate) fn operation_args(args: Args<'_>) -> Option<Args<'_>> {
    local_args(args).or_else(|| query::local_args(args).map(|(_, _, args)| args))
}

/// Only the authenticated Session consumes this envelope. Scripts and replay
/// continue to use their existing local command entry points.
#[cfg(feature = "cluster")]
pub(crate) fn local_args(args: Args<'_>) -> Option<Args<'_>> {
    (args.at(0).eq_ignore_ascii_case(LOCAL) && args.len() >= 3 && catalog_command(args.at(2)))
        .then(|| args.skip(2))
}

#[cfg(feature = "cluster")]
pub(crate) fn blocked_context(name: &[u8]) -> Option<String> {
    (catalog_command(name) || query::command(name)).then(|| {
        format!(
            "-Cannot perform `{}`: Cannot block",
            String::from_utf8_lossy(name).to_ascii_uppercase()
        )
    })
}

/// Neither an outgoing fan-out nor the internal local handler inherits the
/// reactor's history guard. The latter captures its own short local commit.
#[cfg(feature = "cluster")]
pub(crate) fn unlocked(waiters: &Waiters, args: Args<'_>) -> bool {
    args.at(0).eq_ignore_ascii_case(LOCAL)
        || args.at(0).eq_ignore_ascii_case(query::LOCAL)
        || command(args.at(0)) && waiters.search_cluster.distributed()
}

#[derive(Default)]
#[cfg(feature = "cluster")]
pub(crate) struct Budget(usize);
#[cfg(feature = "cluster")]
impl Budget {
    pub(crate) fn charge(&mut self, size: usize) -> io::Result<()> {
        self.0 = self
            .0
            .checked_add(size)
            .filter(|&n| n <= 2 * resp::MAX_FRAME)
            .ok_or_else(|| io::Error::other("Search shard replies exceed service limit"))?;
        Ok(())
    }
}

#[derive(Default)]
#[cfg(feature = "cluster")]
pub(crate) struct Outcome {
    pub(crate) reply: Vec<u8>,
    pub(crate) offset: Option<i64>,
}
#[cfg(feature = "cluster")]
impl Outcome {
    fn error(message: &str) -> Self {
        let mut reply = Vec::new();
        resp::error(&mut reply, message);
        Self {
            reply,
            offset: None,
        }
    }
    fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(b"*2\r\n");
        resp::bulk(out, Some(&self.reply));
        if let Some(offset) = self.offset {
            resp::int(out, offset);
        } else {
            out.extend_from_slice(resp::NIL);
        }
    }
    fn decode(raw: &[u8]) -> io::Result<Self> {
        let mut decoder = resp_codec::Decoder::default();
        let Some((frame, length)) = decoder
            .decode(raw, RespVersion::Resp2, transport::limits())
            .map_err(io::Error::other)?
        else {
            return Err(io::Error::other("invalid Search shard reply"));
        };
        if length != raw.len() {
            return Err(io::Error::other("invalid Search shard reply"));
        }
        if matches!(frame, Frame::Error(_)) {
            return Ok(Self {
                reply: raw.to_vec(),
                offset: None,
            });
        }
        let Frame::Array(mut items) = frame else {
            return Err(io::Error::other("invalid Search shard reply"));
        };
        if items.len() != 2 {
            return Err(io::Error::other("invalid Search shard reply"));
        }
        let offset = match items.pop().unwrap() {
            Frame::NullBulk => None,
            Frame::Integer(offset) => Some(offset),
            _ => return Err(io::Error::other("invalid Search shard offset")),
        };
        let Frame::Bulk(reply) = items.pop().unwrap() else {
            return Err(io::Error::other("invalid Search shard command reply"));
        };
        Ok(Self {
            reply: reply.to_vec(),
            offset,
        })
    }
}

#[cfg(feature = "cluster")]
type Execute = dyn Fn(Task) + Send + Sync;

/// A local commit can precede a remote timeout. Retain its exact history
/// position independently of the complete fan-out reply for the caller's WAIT.
#[derive(Default)]
#[cfg(feature = "cluster")]
pub(crate) struct Progress {
    reply: Option<Outcome>,
    own_offset: Option<i64>,
}
#[cfg(feature = "cluster")]
impl Progress {
    pub(crate) fn record_offset(&mut self, offset: Option<i64>) {
        if offset.is_some() {
            self.own_offset = offset;
        }
    }
    fn complete(&mut self, result: Outcome) {
        self.record_offset(result.offset);
        self.reply = Some(result);
    }
}

#[derive(Default)]
#[cfg(feature = "cluster")]
pub(crate) struct Coordinator {
    cluster: OnceLock<Weak<crate::cluster::Cluster>>,
    execute: OnceLock<Arc<Execute>>,
    queue: Mutex<Option<SyncSender<Task>>>,
    bytes: Arc<AtomicUsize>,
}
#[cfg(feature = "cluster")]
struct Reservation {
    bytes: Arc<AtomicUsize>,
    size: usize,
}
#[cfg(feature = "cluster")]
impl Drop for Reservation {
    fn drop(&mut self) {
        self.bytes.fetch_sub(self.size, Ordering::AcqRel);
    }
}
#[cfg(feature = "cluster")]
struct Task {
    data: Vec<u8>,
    spans: Vec<(usize, usize)>,
    auth: Auth,
    version: RespVersion,
    client: Weak<Record>,
    reply: Arc<Mutex<Progress>>,
    deadline: Instant,
    _reservation: Reservation,
}
#[cfg(feature = "cluster")]
pub(crate) struct Pending {
    reply: Arc<Mutex<Progress>>,
    deadline: Instant,
}
#[cfg(feature = "cluster")]
impl Pending {
    pub(crate) fn deadline(&self) -> Instant {
        self.deadline
    }
    #[cfg(feature = "replication")]
    pub(crate) fn offset(&self) -> Option<i64> {
        self.reply.lock().unwrap().own_offset
    }
    pub(crate) fn poll(&mut self, out: &mut Vec<u8>) -> bool {
        if let Some(result) = self.reply.lock().unwrap().reply.take() {
            out.extend_from_slice(&result.reply);
            true
        } else if Instant::now() >= self.deadline {
            resp::error(out, TIMEOUT);
            true
        } else {
            false
        }
    }
}

#[cfg(feature = "cluster")]
impl Coordinator {
    pub(crate) fn topology(&self) -> Topology {
        if let Some(topology) = self
            .cluster
            .get()
            .and_then(Weak::upgrade)
            .and_then(|cluster| cluster.search_topology())
        {
            return topology;
        }
        Topology {
            own: String::new(),
            shards: Vec::new(),
        }
    }
    pub(crate) fn distributed(&self) -> bool {
        self.cluster
            .get()
            .and_then(Weak::upgrade)
            .is_some_and(|cluster| cluster.has_multiple_shards())
    }

    /// Shared authenticated, bounded transport for directory and query RPCs.
    /// Caller names carry context; Redis authorizes at the coordinating node,
    /// not against independently configured users on each remote shard.
    pub(crate) fn call(
        &self,
        shard: &Shard,
        command: &[&[u8]],
        deadline: Instant,
    ) -> io::Result<Vec<u8>> {
        let cluster = self
            .cluster
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| io::Error::other("Search cluster is unavailable"))?;
        transport::request(shard.address, &cluster.internal_secret(), command, deadline)
    }

    pub(crate) fn dispatch(
        &self,
        args: Args<'_>,
        auth: Auth,
        version: RespVersion,
        client: &Arc<Record>,
    ) -> io::Result<Option<Pending>> {
        if !command(args.at(0)) || !self.distributed() {
            return Ok(None);
        }
        let Some(execute) = self.execute.get() else {
            return Ok(None);
        };
        let size = args.tail(0).map(<[u8]>::len).sum::<usize>();
        let reserved = args
            .len()
            .checked_mul(std::mem::size_of::<(usize, usize)>())
            .and_then(|spans| size.checked_add(spans))
            .filter(|&n| n <= MAX_PENDING_BYTES)
            .ok_or_else(|| io::Error::other("Search command queue is full"))?;
        self.bytes
            .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current
                    .checked_add(reserved)
                    .filter(|&n| n <= MAX_PENDING_BYTES)
            })
            .map_err(|_| io::Error::other("Search command queue is full"))?;
        let reservation = Reservation {
            bytes: self.bytes.clone(),
            size: reserved,
        };
        let mut data = Vec::with_capacity(size);
        let spans = args
            .tail(0)
            .map(|part| {
                let start = data.len();
                data.extend_from_slice(part);
                (start, data.len())
            })
            .collect();
        let reply = Arc::new(Mutex::new(Progress::default()));
        let deadline = Instant::now() + DEADLINE;
        let task = Task {
            data,
            spans,
            auth,
            version,
            client: Arc::downgrade(client),
            reply: reply.clone(),
            deadline,
            _reservation: reservation,
        };
        let mut queue = self.queue.lock().unwrap();
        if queue.is_none() {
            let (send, receive) = mpsc::sync_channel::<Task>(64);
            let receive = Arc::new(Mutex::new(receive));
            for index in 0..4 {
                let receive = receive.clone();
                let execute = execute.clone();
                std::thread::Builder::new()
                    .name(format!("nazo-search-{index}"))
                    .spawn(move || {
                        loop {
                            let Ok(task) = receive.lock().unwrap().recv() else {
                                break;
                            };
                            let reply = task.reply.clone();
                            let client = task.client.clone();
                            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                execute(task)
                            }))
                            .is_err()
                            {
                                reply
                                    .lock()
                                    .unwrap()
                                    .complete(Outcome::error("-ERR Search worker failed"));
                                if let Some(client) = client.upgrade() {
                                    client.wake();
                                }
                            }
                        }
                    })?;
            }
            *queue = Some(send);
        }
        queue
            .as_ref()
            .unwrap()
            .try_send(task)
            .map_err(|_| io::Error::other("Search command queue is full"))?;
        Ok(Some(Pending { reply, deadline }))
    }

    fn catalog(
        &self,
        args: Args<'_>,
        caller: &[u8],
        deadline: Instant,
        progress: &Mutex<Progress>,
    ) -> Outcome {
        let topology = self.topology();
        if topology.shards.is_empty() {
            return Outcome::error("-SEARCH_SLOTS_UNAVAIL Search cluster has no serving shards");
        }
        let mut command = vec![LOCAL, caller];
        command.extend(args.tail(0));
        let mut result = Outcome {
            reply: resp::OK.to_vec(),
            offset: None,
        };
        let mut failed = false;
        let mut budget = Budget::default();
        // The own shard also enters through its normal Session admission. No
        // reactor activity cell or history guard is shared with this worker.
        for batch in topology.shards.chunks(4) {
            let received = std::thread::scope(|scope| {
                let workers = batch
                    .iter()
                    .map(|shard| {
                        let command = &command;
                        let own = shard.id == topology.own;
                        scope.spawn(move || {
                            let raw = self.call(shard, command, deadline)?;
                            let reply = Outcome::decode(&raw)?;
                            if own {
                                progress.lock().unwrap().record_offset(reply.offset);
                            }
                            Ok((raw.len(), reply))
                        })
                    })
                    .collect::<Vec<_>>();
                workers
                    .into_iter()
                    .map(|worker| {
                        worker
                            .join()
                            .unwrap_or_else(|_| Err(io::Error::other("Search shard worker failed")))
                    })
                    .collect::<Vec<_>>()
            });
            for (shard, response) in batch.iter().zip(received) {
                let response = response.and_then(|(size, reply)| {
                    budget.charge(size)?;
                    Ok(reply)
                });
                match response {
                    Ok(reply) => {
                        if shard.id == topology.own {
                            result.offset = reply.offset;
                        }
                        if reply.reply.first() == Some(&b'-') && !failed {
                            result.reply = reply.reply;
                            failed = true;
                        }
                    }
                    Err(error) if !failed => {
                        result.reply = if matches!(
                            error.kind(),
                            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                        ) {
                            Outcome::error(TIMEOUT).reply
                        } else {
                            Outcome::error(&format!("-ERR Search shard request failed: {error}"))
                                .reply
                        };
                        failed = true;
                    }
                    Err(_) => {}
                }
            }
        }
        if !failed && self.topology() != topology {
            result.reply =
                Outcome::error("-SEARCH_SLOTS_UNAVAIL Search cluster topology changed").reply;
        }
        result
    }
}

/// This is the only path for an incoming directory RPC. The outer Session
/// already owns normal command admission; its history exclusion is explicit.
#[cfg(feature = "cluster")]
pub(crate) fn local(
    db: &impl Engine,
    database: u64,
    args: Args<'_>,
    waiters: &Waiters,
    out: &mut Vec<u8>,
) -> io::Result<()> {
    #[cfg(feature = "replication")]
    if waiters.follower.active() {
        Outcome::error("-READONLY You can't write against a read only replica.").encode(out);
        return Ok(());
    }
    let result = local_execution(db, waiters, |out| {
        crate::search::run(
            db,
            nazo_state::DatabaseId(database),
            args,
            RespVersion::Resp2,
            &waiters.search,
            out,
            #[cfg(feature = "replication")]
            &waiters.primary,
        )
        .map(|_| ())
    })?;
    result.encode(out);
    Ok(())
}

/// A shard RPC owns exactly one local command capture. Serialization and
/// cross-node I/O remain outside this short history guard.
#[cfg(feature = "cluster")]
fn local_execution(
    _db: &impl Engine,
    _waiters: &Waiters,
    run: impl FnOnce(&mut Vec<u8>) -> io::Result<()>,
) -> io::Result<Outcome> {
    #[cfg(feature = "replication")]
    let primary = &_waiters.primary;
    #[cfg(feature = "replication")]
    let mut history = primary.lock_if_active();
    // Shard RPCs have their own command envelope, so key routing at the
    // coordinator cannot establish that this shard is safe to serve.
    #[cfg(feature = "cluster")]
    if _waiters
        .cluster
        .as_ref()
        .is_some_and(|cluster| cluster.routing_fenced())
    {
        return Ok(Outcome::error(crate::cluster::CLUSTER_DOWN));
    }
    #[cfg(feature = "replication")]
    if let Some(history) = history.as_mut() {
        primary.preflight(history, _db);
    }
    #[cfg(feature = "replication")]
    let before = history.as_ref().map(|state| state.offset());
    let mut result = Outcome::default();
    let execution = run(&mut result.reply);
    #[cfg(feature = "replication")]
    if let Some(history) = history.as_mut() {
        let after = primary.capture(history, _db);
        if before != Some(after) {
            result.offset = Some(after);
        }
    }
    #[cfg(feature = "replication")]
    drop(history);
    execution?;
    Ok(result)
}

#[cfg(feature = "cluster")]
pub(crate) fn bind<E: EngineSource + Send + Sync + 'static>(
    db: &Arc<E>,
    shared: &Arc<Waiters>,
) -> io::Result<()> {
    let Some(cluster) = &shared.cluster else {
        return Ok(());
    };
    let _ = shared.search_cluster.cluster.set(Arc::downgrade(cluster));
    let db = Arc::downgrade(db);
    let waiters = Arc::downgrade(shared);
    shared
        .search_cluster
        .execute
        .set(Arc::new(move |mut task| {
            let (Some(db), Some(shared), Some(client)) =
                (db.upgrade(), waiters.upgrade(), task.client.upgrade())
            else {
                return;
            };
            if client.closed.load(Ordering::Acquire) {
                return;
            }
            db.with_engine(|db| {
                let args = Args::from_spans(&task.data, &task.spans);
                let _authority = task.auth.enter();
                let _clock = crate::command_clock::CommandClock::enter();
                let _diagnostics =
                    crate::diagnostics::enter(&shared.clients, &client, &shared.cluster);
                let observation = crate::diagnostics::Probe::start(args).location(0);
                let mut denied = Vec::new();
                let result = if Instant::now() >= task.deadline {
                    Outcome::error(TIMEOUT)
                } else if !task.auth.authorize(&shared.acl, args, &mut denied) {
                    Outcome {
                        reply: denied,
                        offset: None,
                    }
                } else if query::command(args.at(0)) {
                    query::run(
                        db,
                        &shared,
                        args,
                        task.version,
                        task.auth.name(),
                        task.deadline,
                        &task.reply,
                    )
                } else {
                    match shared.search.authorize(db, args) {
                        Ok(true) => shared.search_cluster.catalog(
                            args,
                            task.auth.name(),
                            task.deadline,
                            &task.reply,
                        ),
                        Ok(false) => Outcome::error(PERMISSION),
                        Err(error) => Outcome::error(&format!("-ERR {error}")),
                    }
                };
                observation.finish(args, &result.reply, 0);
                task.reply.lock().unwrap().complete(result);
                client.wake();
            });
        }))
        .map_err(|_| io::Error::other("Search coordinator already bound"))
}

#[cfg(test)]
#[path = "../tests/unit/search_cluster/tests.rs"]
mod tests;
