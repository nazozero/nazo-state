//! Actual downstream sessions, byte offsets and bounded PSYNC history.
use crate::{
    engine::Engine,
    resp::{self, Args},
};
use std::{
    collections::{BTreeMap, VecDeque},
    io::{self, Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, TryLockError,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    thread,
    time::{Duration, UNIX_EPOCH},
};
const BACKLOG: usize = 1 << 20;

#[cfg(test)]
#[path = "primary/tests.rs"]
mod tests;

fn spawn_worker(work: impl FnOnce() + Send + 'static) -> io::Result<thread::JoinHandle<()>> {
    #[cfg(test)]
    tests::reject_if_armed()?;
    thread::Builder::new()
        .name("nazo-primary-replica".into())
        .spawn(work)
}

struct PeerRegistration {
    primary: Arc<Primary>,
    token: u64,
}
impl Drop for PeerRegistration {
    fn drop(&mut self) {
        let peer = self
            .primary
            .replicas
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.token);
        // Peer retirement closes the client and wakes its reactor. Keep those
        // callbacks outside the registration lock, including during unwind.
        drop(peer);
    }
}

fn spawn_peer(
    primary: &Arc<Primary>,
    token: u64,
    work: impl FnOnce() + Send + 'static,
) -> io::Result<thread::JoinHandle<()>> {
    let registration = PeerRegistration {
        primary: primary.clone(),
        token,
    };
    // Ownership precedes launch: a rejected spawn drops the same registration
    // that normal completion and worker unwind release.
    spawn_worker(move || {
        let _registration = registration;
        work();
    })
}

#[derive(Clone, Copy)]
struct Ownership {
    last: u64,
    mixed: bool,
}
impl Ownership {
    fn new(last: u64) -> Self {
        Self { last, mixed: false }
    }
    fn observe(&mut self, next: Self) {
        self.mixed |= next.mixed || self.last != next.last;
        self.last = next.last;
    }
}
fn merge_dirty(target: &mut BTreeMap<Vec<u8>, Ownership>, next: BTreeMap<Vec<u8>, Ownership>) {
    for (key, owner) in next {
        target
            .entry(key)
            .and_modify(|previous| previous.observe(owner))
            .or_insert(owner);
    }
}
#[derive(Default)]
pub(crate) struct Primary {
    active: AtomicBool,
    pending_ack: AtomicBool,
    published_offset: AtomicI64,
    published_first: AtomicI64,
    published_bytes: AtomicI64,
    identity: Mutex<String>,
    publications: Mutex<Publications>,
    dirty: Mutex<BTreeMap<Vec<u8>, Ownership>>,
    observer: OnceLock<Arc<nazo_state::KeyObserver>>,
    // Replica feedback must remain reachable while a script owns the history
    // transaction. This registry never waits for storage or history.
    replicas: Mutex<BTreeMap<u64, Arc<Peer>>>,
    pub(super) state: Mutex<State>,
}

/// Bound unflushed publication history just like the committed backlog. A
/// single larger frame is retained whole; an omitted prefix advances the byte
/// position and requires an older replica to synchronize again.
#[derive(Default)]
pub(crate) struct Publications {
    frames: VecDeque<Vec<u8>>,
    bytes: usize,
    omitted: i64,
    covered: BTreeMap<Vec<u8>, u64>,
    pub(crate) failed: bool,
}
impl Publications {
    pub(crate) fn effect(&mut self, frame: Vec<u8>, keys: Vec<Vec<u8>>, owner: u64) {
        self.covered
            .extend(keys.into_iter().map(|key| (key, owner)));
        if !frame.is_empty() && super::effects::replicate_enabled() {
            self.push(frame);
        }
        if self.omitted != 0 {
            self.failed = true;
            self.covered.clear();
        }
    }
    pub(crate) fn function(&mut self, args: Args<'_>) {
        let mut bytes = Vec::new();
        wire(&mut bytes, &args.tail(0).collect::<Vec<_>>());
        self.effect(
            bytes,
            vec![crate::script::library::CATALOG.to_vec()],
            super::effects::owner(),
        );
    }
    pub(crate) fn publish(&mut self, channel: &[u8], payload: &[u8], shard: bool) {
        let mut bytes = Vec::new();
        wire(
            &mut bytes,
            &[
                if shard { b"SPUBLISH" } else { b"PUBLISH" },
                channel,
                payload,
            ],
        );
        self.push(bytes);
    }
    fn push(&mut self, frame: Vec<u8>) {
        self.bytes += frame.len();
        self.frames.push_back(frame);
        while self.frames.len() > 1 && self.bytes > BACKLOG {
            let removed = self.frames.pop_front().unwrap().len();
            self.bytes -= removed;
            self.omitted += removed as i64;
        }
    }
    fn extend(&mut self, incoming: Self) {
        self.failed |= incoming.failed;
        self.covered.extend(incoming.covered);
        self.omitted += incoming.omitted;
        if incoming.omitted != 0 {
            self.omitted += self.bytes as i64;
            self.frames.clear();
            self.bytes = 0;
        }
        for frame in incoming.frames {
            self.push(frame);
        }
        if self.omitted != 0 && !self.covered.is_empty() {
            self.failed = true;
            self.covered.clear();
        }
    }
    fn append_to(self, state: &mut State, payload: &mut Vec<u8>) {
        if self.omitted != 0 {
            state.backlog.clear();
            state.offset += self.omitted;
        }
        for frame in self.frames {
            payload.extend_from_slice(&frame);
        }
    }
}
#[derive(Default)]
pub(crate) struct State {
    id: String,
    offset: i64,
    backlog: VecDeque<(i64, Arc<[u8]>)>,
    next: u64,
}
struct Peer {
    ip: Vec<u8>,
    port: i64,
    client: Arc<crate::client::Record>,
    online: AtomicBool,
    feedback: Mutex<Feedback>,
}
impl Drop for Peer {
    fn drop(&mut self) {
        self.client.closed.store(true, Ordering::Release);
        self.client.forget_tracking();
        self.client.wake();
    }
}
#[derive(Clone, Copy, Default)]
pub(crate) struct Options {
    pub(crate) rdb_only: bool,
    pub(crate) exclude_data: bool,
    pub(crate) exclude_functions: bool,
    pub(crate) no_checksum: bool,
    pub(crate) no_compress: bool,
    pub(crate) eof: bool,
    pub(crate) psync2: bool,
}
struct Feedback {
    ack: Option<i64>,
    last_ack: std::time::Instant,
}
pub(crate) fn wire(out: &mut Vec<u8>, args: &[&[u8]]) {
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', args.len() as i64));
    for s in args {
        resp::bulk(out, Some(s));
    }
}
pub(crate) fn unpack(k: &[u8]) -> io::Result<(u64, &[u8])> {
    if k.first() != Some(&255) {
        return Ok((0, k));
    }
    let (db, key) = k[1..]
        .split_first_chunk::<8>()
        .ok_or_else(|| io::Error::other("unsupported service metadata in replication snapshot"))?;
    Ok((u64::from_be_bytes(*db), key))
}
fn deadline(at: Option<std::time::Instant>) -> io::Result<Option<u64>> {
    at.map(|at| {
        crate::engine::clock()
            .sample_at(at)
            .and_then(|(wall, _)| wall.duration_since(UNIX_EPOCH).ok())
            .and_then(|value| u64::try_from(value.as_millis()).ok())
            .ok_or_else(|| io::Error::other("invalid replication TTL"))
    })
    .transpose()
}
pub(crate) fn id() -> String {
    use sha1::{Digest, Sha1};
    use std::hash::{BuildHasher, RandomState};
    let rng = RandomState::new();
    let mut hash = Sha1::new();
    for i in 0..4 {
        hash.update(rng.hash_one(i).to_le_bytes());
    }
    format!("{:x}", hash.finalize())
}
impl State {
    pub(crate) fn offset(&self) -> i64 {
        self.offset
    }
    fn append(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        self.backlog.push_back((self.offset, Arc::from(bytes)));
        self.offset += self.backlog.back().unwrap().1.len() as i64;
        while self.backlog.len() > 1
            && self.offset - self.backlog.front().unwrap().0 > BACKLOG as i64
        {
            self.backlog.pop_front();
        }
    }
    fn refresh(
        &mut self,
        read: Option<&dyn nazo_state::TransactionRead>,
        dirty: &BTreeMap<Vec<u8>, Ownership>,
        publications: Publications,
    ) -> io::Result<i64> {
        if publications.failed {
            return Err(io::Error::other(
                "unrepresentable ordered replication effect",
            ));
        }
        if !publications.covered.is_empty()
            && dirty.iter().any(|(key, owner)| {
                owner.mixed || publications.covered.get(key) != Some(&owner.last)
            })
        {
            // An embedded write can interleave outside the TCP history lock.
            // Its order relative to a semantic command must never be guessed.
            return Err(io::Error::other(
                "concurrent unjournaled storage publication",
            ));
        }
        let mut fallback = Vec::new();
        let mut selected = None;
        for physical in dirty.keys() {
            if publications.covered.contains_key(physical) {
                continue;
            }
            let read = read.ok_or_else(|| io::Error::other("missing replication read boundary"))?;
            let row = read.entry(physical);
            if physical == crate::script::library::CATALOG {
                if let Some(row) = row {
                    crate::script::library::rdb_body(row.value).map_err(io::Error::other)?;
                    wire(
                        &mut fallback,
                        &[b"FUNCTION", b"RESTORE", row.value, b"FLUSH"],
                    );
                } else {
                    wire(&mut fallback, &[b"FUNCTION", b"FLUSH", b"SYNC"]);
                }
                continue;
            }
            if super::rdb::search::metadata(physical) {
                return Err(io::Error::other("unjournaled Search catalog publication"));
            }
            let (database, key) = unpack(physical)?;
            if selected != Some(database) {
                wire(&mut fallback, &[b"SELECT", database.to_string().as_bytes()]);
                selected = Some(database);
            }
            if let Some(row) = row {
                let data = super::rdb::object_at(row.value, key, true)?;
                let dump = super::rdb::dump(&data);
                wire(
                    &mut fallback,
                    &[
                        b"RESTORE",
                        key,
                        deadline(row.expires_at)?
                            .unwrap_or(0)
                            .to_string()
                            .as_bytes(),
                        &dump,
                        b"REPLACE",
                        b"ABSTTL",
                    ],
                );
                wire(
                    &mut fallback,
                    &[
                        b"BLESS",
                        if row.no_evict { b"SET" } else { b"CLEAR" },
                        key,
                        b"NO-EVICT",
                    ],
                );
            } else {
                wire(&mut fallback, &[b"DEL", key]);
            }
        }
        let mut payload = Vec::new();
        publications.append_to(self, &mut payload);
        payload.extend(fallback);
        if !payload.is_empty() {
            let mut atomic = Vec::new();
            wire(&mut atomic, &[b"MULTI"]);
            atomic.extend(payload);
            wire(&mut atomic, &[b"EXEC"]);
            self.append(atomic);
        }
        Ok(self.offset)
    }
    fn reset(&mut self) {
        self.id = id();
        self.backlog.clear();
        self.offset = 0;
    }
    pub(crate) fn snapshot(read: &dyn nazo_state::TransactionRead) -> io::Result<Vec<u8>> {
        Self::snapshot_with(read, Options::default())
    }
    fn snapshot_with(
        read: &dyn nazo_state::TransactionRead,
        options: Options,
    ) -> io::Result<Vec<u8>> {
        let mut out = b"REDIS0017".to_vec();
        if !options.exclude_functions
            && let Some(row) = read.entry(crate::script::library::CATALOG)
        {
            if row.expires_at.is_some() {
                return Err(io::Error::other("function catalog has an expiration"));
            }
            out.extend_from_slice(
                crate::script::library::rdb_body(row.value).map_err(io::Error::other)?,
            );
        }
        let catalog = if options.exclude_data {
            None
        } else {
            read.entry(nazo_state::native::search::order::CATALOG)
        };
        if let Some(row) = catalog {
            if row.expires_at.is_some() {
                return Err(io::Error::other("Search metadata has an expiration"));
            }
            super::rdb::search::before(row.value, &mut out)?;
        }
        let mut selected = None;
        if !options.exclude_data {
            read.visit(&mut |physical, row| {
                if physical == crate::script::library::CATALOG
                    || super::rdb::search::metadata(physical)
                {
                    return Ok(());
                }
                let (database, key) = unpack(physical)?;
                if selected != Some(database) {
                    out.push(254);
                    super::rdb::len(&mut out, database);
                    selected = Some(database);
                }
                if let Some(at) = deadline(row.expires_at)? {
                    out.push(252);
                    out.extend_from_slice(&at.to_le_bytes());
                }
                if row.no_evict {
                    out.push(241);
                }
                if nazo_state::native::value_type(row.value)? == "string" {
                    // Large strings already have their final RDB representation.
                    // Avoid allocating and copying a second complete object body.
                    out.push(0);
                    super::rdb::string_out(&mut out, key);
                    super::rdb::string_out(&mut out, nazo_state::native::decode_string(row.value)?);
                } else {
                    let data = super::rdb::object_at(row.value, key, true)?;
                    out.push(data[0]);
                    super::rdb::string_out(&mut out, key);
                    out.extend_from_slice(&data[1..]);
                }
                Ok(())
            })?;
        }
        if let Some(row) = catalog {
            super::rdb::search::after(row.value, &mut out)?;
        }
        out.push(255);
        // Values are emitted without compression, also satisfying an explicit
        // rdb-no-compress request without an alternate snapshot encoder.
        let checksum = if options.no_checksum {
            0
        } else {
            super::rdb::crc64(&out)
        };
        out.extend_from_slice(&checksum.to_le_bytes());
        Ok(out)
    }
}
impl Primary {
    pub(crate) fn failover_replicas(&self) -> Vec<(SocketAddr, Option<i64>)> {
        self.replicas
            .lock()
            .unwrap()
            .values()
            .filter_map(|peer| {
                let ip = std::str::from_utf8(&peer.ip).ok()?.parse().ok()?;
                let port = u16::try_from(peer.port).ok()?;
                Some((
                    SocketAddr::new(ip, port),
                    peer.online
                        .load(Ordering::Acquire)
                        .then(|| peer.feedback.lock().unwrap().ack.unwrap_or(0)),
                ))
            })
            .collect()
    }
    pub(crate) fn failover_cursor(&self, db: &impl Engine) -> (String, i64) {
        let mut state = self.state.lock().unwrap();
        self.capture(&mut state, db);
        (state.id.clone(), state.offset)
    }
    pub(crate) fn disconnect_replicas(&self) {
        self.replicas.lock().unwrap().clear();
    }
    fn identity(&self) -> String {
        let mut current = self.identity.lock().unwrap();
        if current.is_empty() {
            *current = id();
        }
        current.clone()
    }
    fn published(&self, state: &State) {
        self.published_first.store(
            state.backlog.front().map_or(0, |row| row.0 + 1),
            Ordering::Relaxed,
        );
        self.published_bytes.store(
            state.backlog.front().map_or(0, |row| state.offset - row.0),
            Ordering::Relaxed,
        );
        self.published_offset.store(state.offset, Ordering::Release);
    }
    pub(crate) fn enable(self: &Arc<Self>, db: &impl Engine) -> io::Result<()> {
        if !self.active() {
            self.ensure_observer(db)?;
            self.active.store(true, Ordering::Release);
        }
        Ok(())
    }
    fn ensure_observer(self: &Arc<Self>, db: &impl Engine) -> io::Result<()> {
        // Register outside the history lock: registration acquires shard locks,
        // and a writer may already own history before acquiring those shards.
        let observer = self.observer.get_or_init(|| {
            let primary = Arc::downgrade(self);
            Arc::new(move |key, kind| {
                if matches!(kind, nazo_state::KeyPublication::Write)
                    && super::effects::key(key)
                    && let Some(primary) = primary.upgrade()
                    && primary.active()
                {
                    let owner = super::effects::written(key);
                    let mut dirty = primary.dirty.lock().unwrap();
                    dirty
                        .entry(key.to_vec())
                        .and_modify(|previous| previous.observe(Ownership::new(owner)))
                        .or_insert_with(|| Ownership::new(owner));
                }
            })
        });
        db.observe_keys(observer)
    }
    fn refresh(&self, state: &mut State, db: &impl Engine) -> io::Result<i64> {
        // An ordered command's accepted effects already contain everything
        // needed for replay. This path does not scan or copy the dataset.
        let mut dirty = std::mem::take(&mut *self.dirty.lock().unwrap());
        let mut publications = std::mem::take(&mut *self.publications.lock().unwrap());
        if dirty
            .keys()
            .all(|key| publications.covered.contains_key(key))
        {
            return state.refresh(None, &dirty, publications);
        }
        // Unjournaled embedded writes and maintenance are sampled together
        // under the storage boundary. Drain notifications only after obtaining
        // those guards, so a value cannot get ahead of its publication token.
        db.command_scope(|read| {
            merge_dirty(&mut dirty, std::mem::take(&mut *self.dirty.lock().unwrap()));
            publications.extend(std::mem::take(&mut *self.publications.lock().unwrap()));
            let offset = state.refresh(Some(read), &dirty, publications)?;
            Ok((Vec::new(), offset))
        })
    }
    pub(crate) fn pause_barrier(&self, set_pause: impl FnOnce(i64)) {
        let history = self.state.lock().unwrap();
        set_pause(history.offset);
    }
    pub(crate) fn offset(&self) -> i64 {
        // Cluster metadata and deferred bus publications also run inside an
        // EXEC that owns history. Report its committed prefix, as ROLE and
        // INFO do, without reacquiring that same history mutex.
        self.published_offset.load(Ordering::Acquire)
    }
    pub(crate) fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub(crate) fn lock_if_active(&self) -> Option<MutexGuard<'_, State>> {
        self.active().then(|| self.state.lock().unwrap())
    }
    /// Classify history exclusions only after replication is enabled. The
    /// predicate must run before taking history: controls remain reachable
    /// while another command, including a busy script, owns that guard.
    pub(crate) fn lock_if_active_unless(
        &self,
        excluded: impl FnOnce() -> bool,
    ) -> Option<MutexGuard<'_, State>> {
        if !self.active() || excluded() {
            return None;
        }
        Some(self.state.lock().unwrap())
    }
    pub(crate) fn preflight(&self, state: &mut State, db: &impl Engine) {
        if !self.dirty.lock().unwrap().is_empty() {
            self.capture(state, db);
        }
    }
    pub(crate) fn capture(&self, state: &mut State, db: &impl Engine) -> i64 {
        if state.id.is_empty() {
            state.id = self.identity();
        }
        let offset = match self.refresh(state, db) {
            Ok(position) => position,
            Err(e) => {
                eprintln!("replication history invalidated: {e}");
                *self.publications.lock().unwrap() = Publications::default();
                state.reset();
                self.identity.lock().unwrap().clone_from(&state.id);
                self.replicas.lock().unwrap().clear();
                0
            }
        };
        self.published(state);
        offset
    }
    /// Called at the store's snapshot publication boundary. The persisted RDB
    /// is the new baseline; downstream replicas must request that baseline too.
    pub(crate) fn snapshot_installed(&self, state: &mut State) {
        self.dirty.lock().unwrap().clear();
        *self.publications.lock().unwrap() = Publications::default();
        state.reset();
        self.identity.lock().unwrap().clone_from(&state.id);
        self.published(state);
        self.replicas.lock().unwrap().clear();
    }
    pub(crate) fn acked(&self, target: i64) -> usize {
        self.replicas
            .lock()
            .unwrap()
            .values()
            .filter(|p| {
                p.online.load(Ordering::Acquire)
                    && p.feedback.lock().unwrap().ack.unwrap_or(0) >= target
            })
            .count()
    }
    pub(crate) fn shutdown_ready(&self) -> bool {
        let target = self.published_offset.load(Ordering::Acquire);
        self.replicas
            .lock()
            .unwrap()
            .values()
            .all(|peer| peer.feedback.lock().unwrap().ack.unwrap_or(0) >= target)
    }
    pub(crate) fn getack(&self) {
        self.pending_ack.store(true, Ordering::Release);
    }
    pub(crate) fn flush_getack(&self, clients: &crate::client::Registry) {
        if !self.pending_ack.load(Ordering::Acquire) {
            return;
        }
        clients.with_replication_active(|| {
            let Ok(mut state) = self.state.try_lock() else {
                return;
            };
            if !self.pending_ack.swap(false, Ordering::AcqRel) {
                return;
            }
            if !self.replicas.lock().unwrap().is_empty() {
                let mut bytes = Vec::new();
                wire(&mut bytes, &[b"REPLCONF", b"GETACK", b"*"]);
                state.append(bytes);
                self.published(&state);
            }
        });
    }
    pub(crate) fn publish(&self, channel: &[u8], payload: &[u8], shard: bool) {
        if self.active() {
            self.publications
                .lock()
                .unwrap()
                .publish(channel, payload, shard);
        }
    }
    pub(crate) fn function(&self, args: Args<'_>) {
        if self.active() {
            self.publications.lock().unwrap().function(args);
        }
    }
    pub(crate) fn effect(&self, frame: Vec<u8>, keys: Vec<Vec<u8>>, owner: u64) {
        if self.active() {
            self.publications.lock().unwrap().effect(frame, keys, owner);
        }
    }
    pub(crate) fn effect_failed(&self) {
        if self.active() {
            self.publications.lock().unwrap().failed = true;
        }
    }
    pub(crate) fn publish_batch(&self, batch: Publications) {
        if self.active()
            && (!batch.frames.is_empty()
                || batch.omitted != 0
                || batch.failed
                || !batch.covered.is_empty())
        {
            self.publications.lock().unwrap().extend(batch);
        }
    }
    pub(crate) fn sweep(
        &self,
        db: &impl Engine,
        waiters: &crate::session::Waiters,
    ) -> io::Result<()> {
        if !self.active() {
            db.sweep()?;
            waiters.memory.admit(db, waiters, false)?;
            waiters.search.sweep(db, self)?;
            return Ok(());
        }
        // A busy command already owns the capture boundary. Maintenance must
        // never park its reactor behind that command merely to perform a sweep.
        let Ok(mut history) = self.state.try_lock() else {
            return Ok(());
        };
        db.sweep()?;
        waiters.memory.admit(db, waiters, false)?;
        waiters.search.sweep(db, self)?;
        self.capture(&mut history, db);
        Ok(())
    }
    pub(crate) fn info(&self) -> String {
        let id = self.identity();
        let replicas = self.replicas.lock().unwrap();
        let mut text = format!(
            "# Replication\r\nrole:master\r\nconnected_slaves:{}\r\nmaster_failover_state:no-failover\r\nmaster_replid:{}\r\nmaster_replid2:{}\r\nmaster_repl_offset:{}\r\nsecond_repl_offset:-1\r\nrepl_backlog_active:{}\r\nrepl_backlog_size:{}\r\nrepl_backlog_first_byte_offset:{}\r\nrepl_backlog_histlen:{}\r\n",
            replicas.len(),
            id,
            "0".repeat(40),
            self.published_offset.load(Ordering::Acquire),
            usize::from(self.active()),
            BACKLOG,
            self.published_first.load(Ordering::Relaxed),
            self.published_bytes.load(Ordering::Relaxed)
        );
        for (i, p) in replicas.values().enumerate() {
            let feedback = p.feedback.lock().unwrap();
            text.push_str(&format!(
                "slave{i}:ip={},port={},state={},offset={},lag={}\r\n",
                String::from_utf8_lossy(&p.ip),
                p.port,
                if p.online.load(Ordering::Acquire) {
                    "online"
                } else {
                    "wait_bgsave"
                },
                feedback.ack.unwrap_or(0),
                feedback.last_ack.elapsed().as_secs()
            ));
        }
        text
    }
    pub(crate) fn role(&self, out: &mut Vec<u8>) {
        let replicas = self.replicas.lock().unwrap();
        let online = replicas
            .values()
            .filter(|peer| peer.online.load(Ordering::Acquire))
            .collect::<Vec<_>>();
        out.extend_from_slice(b"*3\r\n");
        resp::bulk(out, Some(b"master"));
        resp::int(out, self.published_offset.load(Ordering::Acquire));
        out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', online.len() as i64));
        for p in online {
            out.extend_from_slice(b"*3\r\n");
            resp::bulk(out, Some(&p.ip));
            resp::bulk(out, Some(p.port.to_string().as_bytes()));
            resp::bulk(
                out,
                Some(
                    p.feedback
                        .lock()
                        .unwrap()
                        .ack
                        .unwrap_or(0)
                        .to_string()
                        .as_bytes(),
                ),
            );
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn attach(
        self: &Arc<Self>,
        db: &impl Engine,
        sock: &TcpStream,
        port: i64,
        a: Args<'_>,
        options: Options,
        advertised_ip: Option<Vec<u8>>,
        client: Arc<crate::client::Record>,
    ) -> io::Result<()> {
        let legacy = a.at(0).eq_ignore_ascii_case(b"SYNC");
        if a.len() != if legacy { 1 } else { 3 }
            && !(a.len() == 4 && !legacy && a.at(3).eq_ignore_ascii_case(b"FAILOVER"))
        {
            return Err(io::Error::other("invalid SYNC/PSYNC arguments"));
        }
        if !atomic(db) {
            return Err(io::Error::other("replication requires atomic storage"));
        }
        if (options.exclude_data || options.exclude_functions) && !options.eof {
            return Err(io::Error::other("Filtered replica requires EOF capability"));
        }
        let requested = if legacy {
            None
        } else {
            Some(
                std::str::from_utf8(a.at(2))
                    .ok()
                    .and_then(|text| text.parse::<i64>().ok())
                    .ok_or_else(|| io::Error::other("value is not an integer or out of range"))?,
            )
        };
        self.enable(db)?;
        let mut s = self.state.lock().unwrap();
        if self.replicas.lock().unwrap().len() >= 64 {
            return Err(io::Error::other("replica connection limit exceeded"));
        }
        if s.id.is_empty() {
            s.id = self.identity();
        }
        self.capture(&mut s, db);
        let offset = if !legacy && a.at(1).eq_ignore_ascii_case(s.id.as_bytes()) {
            requested
                .and_then(|v| v.checked_sub(1))
                .filter(|o| *o <= s.offset && *o >= s.backlog.front().map_or(s.offset, |r| r.0))
        } else {
            None
        };
        let (start, initial) = if let Some(at) = offset {
            (
                at,
                if options.psync2 {
                    format!("+CONTINUE {}\r\n", s.id).into_bytes()
                } else {
                    b"+CONTINUE\r\n".to_vec()
                },
            )
        } else {
            let raw = db.command_scope(|read| {
                let dirty = std::mem::take(&mut *self.dirty.lock().unwrap());
                let publications = std::mem::take(&mut *self.publications.lock().unwrap());
                s.refresh(Some(read), &dirty, publications)?;
                Ok((Vec::new(), State::snapshot_with(read, options)?))
            })?;
            let mut buf = if legacy {
                Vec::new()
            } else {
                format!("+FULLRESYNC {} {}\r\n", s.id, s.offset).into_bytes()
            };
            if options.eof {
                let marker = id();
                buf.extend_from_slice(format!("$EOF:{marker}\r\n").as_bytes());
                buf.extend(raw);
                buf.extend_from_slice(marker.as_bytes());
            } else {
                buf.extend_from_slice(format!("${}\r\n", raw.len()).as_bytes());
                buf.extend(raw);
            }
            (s.offset, buf)
        };
        let mut peer = sock.try_clone()?;
        let addr = sock.peer_addr()?;
        let token = s.next;
        s.next = s.next.wrapping_add(1);
        let feedback = Arc::new(Peer {
            ip: advertised_ip.unwrap_or_else(|| addr.ip().to_string().into_bytes()),
            port,
            client: client.clone(),
            online: AtomicBool::new(false),
            feedback: Mutex::new(Feedback {
                ack: None,
                last_ack: std::time::Instant::now(),
            }),
        });
        let one_shot = options.rdb_only && offset.is_none();
        if !one_shot {
            self.replicas
                .lock()
                .unwrap()
                .insert(token, feedback.clone());
        }
        let stop_after = (options.rdb_only && offset.is_some()).then_some(s.offset);
        let primary = self.clone();
        drop(spawn_peer(self, token, move || {
            let result = (|| -> io::Result<()> {
                peer.set_nonblocking(false)?;
                peer.set_read_timeout(Some(Duration::from_millis(20)))?;
                peer.set_write_timeout(Some(Duration::from_secs(5)))?;
                peer.write_all(&initial)?;
                if one_shot {
                    return peer.shutdown(Shutdown::Both);
                }
                feedback.online.store(true, Ordering::Release);
                primary.send(&mut peer, token, &feedback, start, stop_after)
            })();
            if let Err(e) = result {
                eprintln!("downstream {addr}: {e}");
            }
        })?);
        client.set_replica();
        Ok(())
    }
    fn send(
        &self,
        peer: &mut TcpStream,
        token: u64,
        feedback: &Peer,
        mut offset: i64,
        stop_after: Option<i64>,
    ) -> io::Result<()> {
        let mut decoder = resp::Decoder::default();
        let mut input = Vec::new();
        loop {
            if feedback.client.closed.load(Ordering::Acquire)
                || !self.replicas.lock().unwrap().contains_key(&token)
            {
                return Ok(());
            }
            let chunks = match self.state.try_lock() {
                Ok(s) => {
                    if s.backlog.front().is_some_and(|(at, _)| *at > offset) {
                        return Err(io::Error::other("replica exceeded backlog"));
                    }
                    s.backlog
                        .iter()
                        .filter(|(start, b)| *start + b.len() as i64 > offset)
                        .filter(|(start, _)| stop_after.is_none_or(|end| *start < end))
                        .cloned()
                        .collect::<Vec<_>>()
                }
                Err(TryLockError::WouldBlock) => Vec::new(),
                Err(TryLockError::Poisoned(_)) => {
                    return Err(io::Error::other("replication history poisoned"));
                }
            };
            for (at, bytes) in chunks {
                let skip = (offset - at).max(0) as usize;
                let end = stop_after.map_or(bytes.len(), |end| {
                    bytes.len().min(end.saturating_sub(at) as usize)
                });
                peer.write_all(&bytes[skip..end])?;
                offset = at + end as i64;
            }
            let mut part = [0; 1024];
            match peer.read(&mut part) {
                Ok(0) => return Ok(()),
                Ok(n) => input.extend_from_slice(&part[..n]),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue;
                }
                Err(e) => return Err(e),
            }
            if input.len() > 8192 {
                return Err(io::Error::other("replica feedback exceeds limit"));
            }
            while let Some(frame) = decoder.parse(&input).map_err(io::Error::other)? {
                let end = match frame {
                    resp::Frame::Command(end) => {
                        let a = decoder.command(&input);
                        if !matches!(a.len(), 3 | 5)
                            || !a.at(0).eq_ignore_ascii_case(b"REPLCONF")
                            || !a.at(1).eq_ignore_ascii_case(b"ACK")
                            || a.len() == 5 && !a.at(3).eq_ignore_ascii_case(b"FACK")
                        {
                            return Err(io::Error::other("unexpected replica feedback"));
                        }
                        let n = std::str::from_utf8(a.at(2))
                            .ok()
                            .and_then(|s| s.parse::<i64>().ok())
                            .filter(|n| *n >= 0 && *n <= offset)
                            .ok_or_else(|| io::Error::other("invalid ACK offset"))?;
                        let mut ack = feedback.feedback.lock().unwrap();
                        ack.ack = Some(ack.ack.map_or(n, |old| old.max(n)));
                        // Redis peers may append durability feedback. WAIT
                        // acknowledges their applied prefix only; no local AOF
                        // state or FACK contract is maintained.
                        let now = std::time::Instant::now();
                        ack.last_ack = now;
                        drop(ack);
                        feedback.client.note_command(a);
                        feedback.client.observe_at(now);
                        end
                    }
                    resp::Frame::EmptyLine(end) => end,
                    _ => return Err(io::Error::other("invalid replica feedback")),
                };
                input.drain(..end);
                decoder.consumed(0);
            }
        }
    }
}
fn atomic<E: Engine>(_: &E) -> bool {
    E::ATOMIC_COMMANDS
}

#[cfg(test)]
mod effect_tests {
    use super::*;

    #[test]
    fn an_inactive_command_is_observed_after_first_replication_enable() {
        let primary = Arc::new(Primary::default());
        let db = crate::engine::Memory::new(1);
        assert!(
            primary
                .lock_if_active_unless(|| panic!("inactive history classified a command"))
                .is_none()
        );

        // Activation can fall between the command's admission and publication.
        // Observer registration precedes active, so this write remains visible
        // even though the command did not obtain a history guard.
        primary.enable(&db).unwrap();
        Engine::put(
            &db,
            b"late",
            &nazo_state::native::encode_string(b"published"),
            None,
        )
        .unwrap();
        assert!(
            primary
                .dirty
                .lock()
                .unwrap()
                .contains_key(b"late".as_slice())
        );
        let mut history = primary.lock_if_active_unless(|| false).unwrap();
        let offset = primary.capture(&mut history, &db);
        assert!(offset > 0);
        assert!(!history.backlog.is_empty());
        assert!(primary.dirty.lock().unwrap().is_empty());
    }

    #[test]
    fn excluded_commands_remain_reachable_while_history_is_owned() {
        let primary = Arc::new(Primary::default());
        primary.active.store(true, Ordering::Release);
        let history = primary.lock_if_active().unwrap();
        let other = primary.clone();
        let (send, receive) = std::sync::mpsc::channel();
        let command = thread::spawn(move || {
            let excluded = other.lock_if_active_unless(|| true).is_none();
            let _ = send.send(excluded);
        });
        let reachable = receive.recv_timeout(Duration::from_secs(5));
        // Release before joining even on failure, so a regression reports a
        // failed assertion instead of leaving the test process deadlocked.
        drop(history);
        command.join().unwrap();
        assert!(reachable.expect("excluded command waited for history"));
    }

    #[test]
    fn ordered_commands_preserve_history_without_a_dataset_snapshot() {
        let mut publication = Publications::default();
        let mut expected = Vec::new();
        for command in [
            vec![b"SELECT".as_slice(), b"3"],
            vec![b"HSET", b"doc", b"title", b"first"],
            vec![
                b"_FT.SYNUPDATE",
                b"index",
                b"group",
                b"SKIPINITIALSCAN",
                b"first",
                b"second",
            ],
            vec![b"HSET", b"doc", b"title", b"second"],
        ] {
            let mut frame = Vec::new();
            wire(&mut frame, &command);
            expected.extend_from_slice(&frame);
            publication.effect(frame, vec![b"doc".to_vec()], 7);
        }
        let mut state = State::default();
        state
            .refresh(
                None,
                &BTreeMap::from([(b"doc".to_vec(), Ownership::new(7))]),
                publication,
            )
            .unwrap();
        let mut atomic = Vec::new();
        wire(&mut atomic, &[b"MULTI"]);
        atomic.extend(expected);
        wire(&mut atomic, &[b"EXEC"]);
        assert_eq!(state.backlog.len(), 1);
        assert_eq!(state.backlog[0].1.as_ref(), atomic);
        assert_eq!(state.offset, atomic.len() as i64);
    }

    #[test]
    fn foreign_writes_cannot_be_suppressed_by_command_coverage() {
        let mut publication = Publications::default();
        publication.effect(b"command".to_vec(), vec![b"key".to_vec()], 8);
        let mut state = State::default();
        let result = state.refresh(
            None,
            &BTreeMap::from([(b"key".to_vec(), Ownership::new(0))]),
            publication,
        );
        assert!(result.is_err());
        assert_eq!(state.offset, 0);
        assert!(state.backlog.is_empty());
    }

    #[test]
    fn an_earlier_host_write_remains_visible_after_a_later_command_write() {
        let mut owner = Ownership::new(0);
        owner.observe(Ownership::new(9));
        let mut publication = Publications::default();
        let mut frame = Vec::new();
        wire(&mut frame, &[b"INCR", b"key"]);
        publication.effect(frame, vec![b"key".to_vec()], 9);
        let mut state = State::default();
        assert!(
            state
                .refresh(
                    None,
                    &BTreeMap::from([(b"key".to_vec(), owner)]),
                    publication
                )
                .is_err()
        );
        assert!(state.backlog.is_empty());
    }

    #[test]
    fn omitted_effect_prefix_is_never_replayed_as_a_complete_transaction() {
        let mut publication = Publications::default();
        publication.effect(vec![b'x'; BACKLOG], vec![b"first".to_vec()], 1);
        publication.effect(vec![b'y'; 32], vec![b"second".to_vec()], 1);
        assert!(publication.failed);
        assert!(publication.covered.is_empty());
        assert!(publication.bytes <= BACKLOG);
        let mut state = State::default();
        assert!(state.refresh(None, &BTreeMap::new(), publication).is_err());
        assert!(state.backlog.is_empty());
    }
}
