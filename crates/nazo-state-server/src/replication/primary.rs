//! Actual downstream sessions, byte offsets and bounded PSYNC history.
use crate::{
    engine::Engine,
    resp::{self, Args},
};
use nazo_state::native::search::ShardStamp;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    io::{self, Read, Write},
    net::{SocketAddr, TcpStream},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, TryLockError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, UNIX_EPOCH},
};
const BACKLOG: usize = 1 << 20;
#[derive(Default)]
pub(crate) struct Primary {
    active: AtomicBool,
    pending_ack: AtomicBool,
    publications: Mutex<Publications>,
    dirty: Mutex<BTreeSet<Vec<u8>>>,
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
    functions: bool,
}
impl Publications {
    pub(crate) fn function(&mut self, args: Args<'_>) {
        let mut bytes = Vec::new();
        wire(&mut bytes, &args.tail(0).collect::<Vec<_>>());
        self.functions = true;
        self.push(bytes);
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
        self.functions |= incoming.functions;
        self.omitted += incoming.omitted;
        if incoming.omitted != 0 {
            self.omitted += self.bytes as i64;
            self.frames.clear();
            self.bytes = 0;
        }
        for frame in incoming.frames {
            self.push(frame);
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
    stamps: Vec<ShardStamp>,
    images: Vec<BTreeMap<Vec<u8>, Row>>,
    backlog: VecDeque<(i64, Arc<[u8]>)>,
    next: u64,
}
#[derive(PartialEq)]
struct Row {
    data: Vec<u8>,
    deadline: Option<u64>,
}
struct Peer {
    addr: SocketAddr,
    port: u16,
    feedback: Mutex<Feedback>,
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
fn unpack(k: &[u8]) -> io::Result<(u64, &[u8])> {
    if k.first() != Some(&255) {
        return Ok((0, k));
    }
    let (db, key) = k[1..]
        .split_first_chunk::<8>()
        .ok_or_else(|| io::Error::other("unsupported service metadata in replication snapshot"))?;
    Ok((u64::from_be_bytes(*db), key))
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
        db: &impl Engine,
        dirty: &BTreeSet<Vec<u8>>,
        publications: Publications,
    ) -> io::Result<i64> {
        let initial = self.stamps.is_empty();
        let mut changes = BTreeMap::<usize, BTreeMap<Vec<u8>, Row>>::new();
        let stamps = db.index_entries(&self.stamps, &mut |shard, entry| {
            let map = changes.entry(shard).or_default();
            if let Some((k, v, at)) = entry {
                if k == crate::script::library::CATALOG {
                    crate::script::library::rdb_body(v).map_err(io::Error::other)?;
                    if at.is_some() {
                        return Err(io::Error::other("function catalog has an expiration"));
                    }
                    map.insert(
                        k.to_vec(),
                        Row {
                            data: v.to_vec(),
                            deadline: None,
                        },
                    );
                    return Ok(true);
                }
                if super::rdb::search::metadata(k) {
                    if at.is_some() {
                        return Err(io::Error::other("Search metadata has an expiration"));
                    }
                    if k == nazo_state::native::search::order::CATALOG {
                        super::rdb::search::Stored::parse(v)?;
                        map.insert(
                            k.to_vec(),
                            Row {
                                data: v.to_vec(),
                                deadline: None,
                            },
                        );
                    }
                    return Ok(true);
                }
                unpack(k)?;
                let deadline = at
                    .map(|d| {
                        crate::engine::clock()
                            .sample_at(d)
                            .and_then(|(wall, _)| wall.duration_since(UNIX_EPOCH).ok())
                            .and_then(|d| u64::try_from(d.as_millis()).ok())
                            .ok_or_else(|| io::Error::other("invalid replication TTL"))
                    })
                    .transpose()?;
                let data = super::rdb::object(v)?;
                map.insert(k.to_vec(), Row { data, deadline });
            }
            Ok(true)
        })?;
        let mut payload = Vec::new();
        if !initial {
            let mut selected = None;
            let mut emit = |physical: &[u8], row: Option<&Row>| -> io::Result<()> {
                if super::rdb::search::metadata(physical) {
                    // Schema commands and indexed data edits need their original
                    // order. Until that publication log is available, invalidate
                    // this history so downstream nodes take a complete AUX image.
                    return Err(io::Error::other(
                        "Search catalog mutation requires full synchronization",
                    ));
                }
                if physical == crate::script::library::CATALOG {
                    // Successful mutators carry their original source and
                    // policy. Replacing the whole catalog on every change
                    // would reset unrelated libraries and miss same-source
                    // LOAD REPLACE initialization. A snapshot installation has
                    // no command log and intentionally replaces all libraries.
                    if !publications.functions {
                        if let Some(row) = row {
                            wire(
                                &mut payload,
                                &[b"FUNCTION", b"RESTORE", &row.data, b"FLUSH"],
                            );
                        } else {
                            wire(&mut payload, &[b"FUNCTION", b"FLUSH", b"SYNC"]);
                        }
                    }
                    return Ok(());
                }
                let (db, key) = unpack(physical)?;
                if selected != Some(db) {
                    wire(&mut payload, &[b"SELECT", db.to_string().as_bytes()]);
                    selected = Some(db);
                }
                if let Some(row) = row {
                    let dump = super::rdb::dump(&row.data);
                    wire(
                        &mut payload,
                        &[
                            b"RESTORE",
                            key,
                            row.deadline.unwrap_or(0).to_string().as_bytes(),
                            &dump,
                            b"REPLACE",
                            b"ABSTTL",
                        ],
                    );
                } else {
                    wire(&mut payload, &[b"DEL", key]);
                }
                Ok(())
            };
            for (shard, now) in &changes {
                let old = &self.images[*shard];
                for k in old.keys().filter(|k| !now.contains_key(*k)) {
                    emit(k, None)?;
                }
                for (k, row) in now {
                    if old.get(k) != Some(row) || dirty.contains(k) {
                        emit(k, Some(row))?;
                    }
                }
            }
        }
        publications.append_to(self, &mut payload);
        if !payload.is_empty() {
            let mut atomic = Vec::new();
            wire(&mut atomic, &[b"MULTI"]);
            atomic.extend(payload);
            wire(&mut atomic, &[b"EXEC"]);
            self.append(atomic);
        }
        self.images.resize_with(stamps.len(), Default::default);
        self.stamps = stamps;
        for (id, rows) in changes {
            self.images[id] = rows;
        }
        Ok(self.offset)
    }
    fn reset(&mut self) {
        self.id = id();
        self.stamps.clear();
        self.images.clear();
        self.backlog.clear();
        self.offset = 0;
    }
    fn snapshot(&self) -> io::Result<Vec<u8>> {
        let mut out = b"REDIS0017".to_vec();
        for rows in &self.images {
            if let Some(row) = rows.get(crate::script::library::CATALOG) {
                out.extend_from_slice(
                    crate::script::library::rdb_body(&row.data).map_err(io::Error::other)?,
                );
            }
            if let Some(row) = rows.get(nazo_state::native::search::order::CATALOG) {
                super::rdb::search::before(&row.data, &mut out)?;
            }
        }
        let mut selected = None;
        for rows in &self.images {
            for (k, row) in rows {
                if k == crate::script::library::CATALOG || super::rdb::search::metadata(k) {
                    continue;
                }
                let (db, key) = unpack(k)?;
                if selected != Some(db) {
                    out.push(254);
                    super::rdb::len(&mut out, db);
                    selected = Some(db);
                }
                if let Some(at) = row.deadline {
                    out.push(252);
                    out.extend_from_slice(&at.to_le_bytes());
                }
                out.push(row.data[0]);
                super::rdb::string_out(&mut out, key);
                out.extend_from_slice(&row.data[1..]);
            }
        }
        for rows in &self.images {
            if let Some(row) = rows.get(nazo_state::native::search::order::CATALOG) {
                super::rdb::search::after(&row.data, &mut out)?;
            }
        }
        out.push(255);
        out.extend_from_slice(&super::rdb::crc64(&out).to_le_bytes());
        Ok(out)
    }
}
impl Primary {
    fn ensure_observer(self: &Arc<Self>, db: &impl Engine) -> io::Result<()> {
        // Register outside the history lock: registration acquires shard locks,
        // and a writer may already own history before acquiring those shards.
        let observer = self.observer.get_or_init(|| {
            let primary = Arc::downgrade(self);
            Arc::new(move |key, kind| {
                if matches!(kind, nazo_state::KeyPublication::Write)
                    && (key.first() != Some(&0xff) || key.len() >= 9)
                    && let Some(primary) = primary.upgrade()
                    && primary.active()
                {
                    primary.dirty.lock().unwrap().insert(key.to_vec());
                }
            })
        });
        db.observe_keys(observer)
    }
    fn refresh(&self, state: &mut State, db: &impl Engine) -> io::Result<i64> {
        // Never hold the dirty mutex while reading storage: publication
        // callbacks enter it while still holding their shard's write lock.
        let dirty = std::mem::take(&mut *self.dirty.lock().unwrap());
        let publications = std::mem::take(&mut *self.publications.lock().unwrap());
        state.refresh(db, &dirty, publications)?;
        Ok(state.offset)
    }
    pub(crate) fn pause_barrier(&self, set_pause: impl FnOnce(i64)) {
        let history = self.state.lock().unwrap();
        set_pause(history.offset);
    }
    pub(crate) fn offset(&self) -> i64 {
        self.state.lock().unwrap().offset
    }
    pub(crate) fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub(crate) fn lock_if_active(&self) -> Option<MutexGuard<'_, State>> {
        self.active().then(|| self.state.lock().unwrap())
    }
    pub(crate) fn capture(&self, state: &mut State, db: &impl Engine) -> i64 {
        match self.refresh(state, db) {
            Ok(position) => position,
            Err(e) => {
                eprintln!("replication history invalidated: {e}");
                *self.publications.lock().unwrap() = Publications::default();
                state.reset();
                self.replicas.lock().unwrap().clear();
                0
            }
        }
    }
    pub(crate) fn acked(&self, target: i64) -> usize {
        self.replicas
            .lock()
            .unwrap()
            .values()
            .filter(|p| p.feedback.lock().unwrap().ack.is_some_and(|n| n >= target))
            .count()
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
    pub(crate) fn publish_batch(&self, batch: Publications) {
        if self.active() && (!batch.frames.is_empty() || batch.omitted != 0) {
            self.publications.lock().unwrap().extend(batch);
        }
    }
    pub(crate) fn sweep(&self, db: &impl Engine) -> io::Result<()> {
        if !self.active() {
            return db.sweep();
        }
        // A busy command already owns the capture boundary. Maintenance must
        // never park its reactor behind that command merely to perform a sweep.
        let Ok(mut history) = self.state.try_lock() else {
            return Ok(());
        };
        db.sweep()?;
        self.capture(&mut history, db);
        Ok(())
    }
    pub(crate) fn info(&self) -> String {
        let mut s = self.state.lock().unwrap();
        if s.id.is_empty() {
            s.id = id();
        }
        let replicas = self.replicas.lock().unwrap();
        let mut text = format!(
            "# Replication\r\nrole:master\r\nconnected_slaves:{}\r\nmaster_failover_state:no-failover\r\nmaster_replid:{}\r\nmaster_replid2:{}\r\nmaster_repl_offset:{}\r\nsecond_repl_offset:-1\r\nrepl_backlog_active:{}\r\nrepl_backlog_size:{}\r\nrepl_backlog_first_byte_offset:{}\r\nrepl_backlog_histlen:{}\r\n",
            replicas.len(),
            s.id,
            "0".repeat(40),
            s.offset,
            usize::from(self.active()),
            BACKLOG,
            s.backlog.front().map_or(0, |p| p.0 + 1),
            s.backlog.front().map_or(0, |p| s.offset - p.0)
        );
        for (i, p) in replicas.values().enumerate() {
            let feedback = p.feedback.lock().unwrap();
            text.push_str(&format!(
                "slave{i}:ip={},port={},state={},offset={},lag={}\r\n",
                p.addr.ip(),
                p.port,
                if feedback.ack.is_some() {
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
        let s = self.state.lock().unwrap();
        let replicas = self.replicas.lock().unwrap();
        out.extend_from_slice(b"*3\r\n");
        resp::bulk(out, Some(b"master"));
        resp::int(out, s.offset);
        out.extend_from_slice(resp::numeric_line(
            &mut [0; 24],
            b'*',
            replicas.len() as i64,
        ));
        for p in replicas.values() {
            out.extend_from_slice(b"*3\r\n");
            for field in [
                p.addr.ip().to_string(),
                p.port.to_string(),
                p.feedback.lock().unwrap().ack.unwrap_or(0).to_string(),
            ] {
                resp::bulk(out, Some(field.as_bytes()));
            }
        }
    }
    pub(crate) fn attach(
        self: &Arc<Self>,
        db: &impl Engine,
        sock: &TcpStream,
        port: u16,
        a: Args<'_>,
    ) -> io::Result<()> {
        let legacy = a.at(0).eq_ignore_ascii_case(b"SYNC");
        if a.len() != if legacy { 1 } else { 3 } {
            return Err(io::Error::other("invalid SYNC/PSYNC arguments"));
        }
        if !atomic(db) {
            return Err(io::Error::other("replication requires atomic storage"));
        }
        self.ensure_observer(db)?;
        let mut s = self.state.lock().unwrap();
        if self.replicas.lock().unwrap().len() >= 64 {
            return Err(io::Error::other("replica connection limit exceeded"));
        }
        if s.id.is_empty() {
            s.id = id();
        }
        self.refresh(&mut s, db)?;
        self.active.store(true, Ordering::Release);
        let offset = if !legacy && a.at(1) == s.id.as_bytes() {
            std::str::from_utf8(a.at(2))
                .ok()
                .and_then(|t| t.parse::<i64>().ok())
                .and_then(|v| v.checked_sub(1))
                .filter(|o| *o <= s.offset && *o >= s.backlog.front().map_or(s.offset, |r| r.0))
        } else {
            None
        };
        let (start, initial) = if let Some(at) = offset {
            (at, b"+CONTINUE\r\n".to_vec())
        } else {
            let raw = s.snapshot()?;
            let mut buf = if legacy {
                Vec::new()
            } else {
                format!("+FULLRESYNC {} {}\r\n", s.id, s.offset).into_bytes()
            };
            buf.extend_from_slice(format!("${}\r\n", raw.len()).as_bytes());
            buf.extend(raw);
            (s.offset, buf)
        };
        let mut peer = sock.try_clone()?;
        let addr = sock.peer_addr()?;
        let token = s.next;
        s.next = s.next.wrapping_add(1);
        let feedback = Arc::new(Peer {
            addr,
            port,
            feedback: Mutex::new(Feedback {
                ack: None,
                last_ack: std::time::Instant::now(),
            }),
        });
        self.replicas
            .lock()
            .unwrap()
            .insert(token, feedback.clone());
        let primary = self.clone();
        let launch = thread::Builder::new()
            .name("nazo-primary-replica".into())
            .spawn(move || {
                let result = (|| -> io::Result<()> {
                    peer.set_nonblocking(false)?;
                    peer.set_read_timeout(Some(Duration::from_millis(20)))?;
                    peer.set_write_timeout(Some(Duration::from_secs(5)))?;
                    peer.write_all(&initial)?;
                    primary.send(&mut peer, token, &feedback, start)
                })();
                primary.replicas.lock().unwrap().remove(&token);
                if let Err(e) = result {
                    eprintln!("downstream {addr}: {e}");
                }
            });
        if let Err(e) = launch {
            self.replicas.lock().unwrap().remove(&token);
            return Err(e);
        }
        Ok(())
    }
    fn send(
        &self,
        peer: &mut TcpStream,
        token: u64,
        feedback: &Peer,
        mut offset: i64,
    ) -> io::Result<()> {
        let mut decoder = resp::Decoder::default();
        let mut input = Vec::new();
        loop {
            if !self.replicas.lock().unwrap().contains_key(&token) {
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
                peer.write_all(&bytes[skip..])?;
                offset = at + bytes.len() as i64;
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
                        if a.len() != 3
                            || !a.at(0).eq_ignore_ascii_case(b"REPLCONF")
                            || !a.at(1).eq_ignore_ascii_case(b"ACK")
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
                        ack.last_ack = std::time::Instant::now();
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
