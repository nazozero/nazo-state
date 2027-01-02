//! One bounded, authenticated transfer per primary. No migration state is
//! consulted on the command data path. The normal topology remains authoritative.
use super::{Args, Cluster, Engine, RespVersion, State, array, fail, resp, transfer};
use crate::Transport as TcpStream;
use crate::engine::EngineSource;
use std::{
    collections::VecDeque,
    io::{self, Read, Write},
    net::SocketAddr,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime},
};

#[cfg(test)]
#[path = "../../tests/unit/cluster/migration.rs"]
mod tests;

const TIMEOUT: Duration = Duration::from_secs(3);
type Runner = dyn Fn(Arc<Task>, Option<TcpStream>) -> io::Result<()> + Send + Sync;
#[derive(Default)]
pub(super) struct Manager {
    run: OnceLock<Arc<Runner>>,
    history: Mutex<VecDeque<Arc<Task>>>,
}
struct Task {
    id: String,
    source: String,
    dest: String,
    ranges: Vec<(u16, u16)>,
    peer: SocketAddr,
    import: bool,
    created: i64,
    progress: Mutex<Progress>,
}
#[derive(Default)]
struct Progress {
    canceled: bool,
    committing: bool,
    end: i64,
    error: String,
    pause: i64,
    keys: i64,
}
fn now() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
fn invalid() -> io::Error {
    io::Error::other("Invalid slot migration request")
}
fn check_ranges(ranges: &mut [(u16, u16)]) -> io::Result<()> {
    ranges.sort_unstable();
    if ranges.is_empty()
        || ranges
            .iter()
            .any(|&(a, b)| a > b || usize::from(b) >= super::SLOT_COUNT)
        || ranges.windows(2).any(|r| r[0].1 >= r[1].0)
    {
        return Err(invalid());
    }
    Ok(())
}
impl Task {
    fn slots(&self) -> impl Iterator<Item = u16> + '_ {
        self.ranges.iter().flat_map(|&(first, last)| first..=last)
    }

    fn assign_destination(&self, state: &mut State) {
        let destination = Arc::from(self.dest.as_str());
        for slot in self.slots() {
            state.assign_slot(slot, Arc::clone(&destination));
        }
    }

    fn validate(&self, s: &State) -> io::Result<()> {
        s.check_persistence()?;
        let (local, remote) = if self.import {
            (&self.dest, &self.source)
        } else {
            (&self.source, &self.dest)
        };
        if &s.own.id != local
            || s.own.master.is_some()
            || s.nodes.get(remote).is_none_or(|n| {
                n.failed
                    || n.master.is_some()
                    || n.address.ip() != self.peer.ip()
                    || n.bus != self.peer.port()
            })
        {
            return Err(io::Error::other("Migration requires two known primaries"));
        }
        if s.nodes().any(|n| n.master.as_ref() == Some(local)) {
            return Err(io::Error::other(
                "Detach replicas before native slot migration",
            ));
        }
        if self.slots().any(|slot| {
            s.owner(slot).is_none_or(|node| node.id != self.source)
                || s.importing.contains_key(&slot)
                || s.migrating.contains_key(&slot)
        }) {
            return Err(io::Error::other(
                "All slots must have the same stable source",
            ));
        }
        Ok(())
    }
    fn granted(&self, state: &State) -> bool {
        !state.fenced
            && state.own.id == self.source
            && state.own.master.is_none()
            && state.released_task.as_ref() == Some(&self.id)
            && self
                .slots()
                .all(|slot| state.owner(slot).is_some_and(|node| node.id == self.dest))
    }
    fn commit(&self) -> io::Result<()> {
        let mut p = self.progress.lock().unwrap();
        if p.canceled {
            return Err(io::Error::other("Migration canceled"));
        }
        p.committing = true;
        Ok(())
    }
    fn finish(&self, result: io::Result<()>) {
        let mut p = self.progress.lock().unwrap();
        if let Err(e) = result {
            p.error = e.to_string()
        }
        p.end = now();
    }
    fn reply(&self, v: RespVersion, out: &mut Vec<u8>) {
        let p = self.progress.lock().unwrap();
        let state = if p.canceled {
            "canceled"
        } else if !p.error.is_empty() {
            "failed"
        } else if p.end != 0 {
            "completed"
        } else if p.committing {
            if self.import {
                "wait-stream-eof"
            } else {
                "send-stream"
            }
        } else if self.import {
            "accumulate-buffer"
        } else {
            "send-bulk-and-stream"
        };
        let slots = self
            .ranges
            .iter()
            .map(|(a, b)| format!("{a}-{b}"))
            .collect::<Vec<_>>()
            .join(" ");
        resp::map_header(out, 18, v);
        for (k, val) in [
            ("id", self.id.as_str()),
            ("slots", &slots),
            ("source", &self.source),
            ("dest", &self.dest),
            ("operation", if self.import { "import" } else { "migrate" }),
            ("state", state),
            ("last_error", &p.error),
            (
                "phase",
                if p.committing {
                    "incremental"
                } else {
                    "snapshot"
                },
            ),
        ] {
            resp::bulk(out, Some(k.as_bytes()));
            resp::bulk(out, Some(val.as_bytes()));
        }
        let complete = state == "completed";
        for (k, val) in [
            ("retries", 0),
            ("create_time", self.created),
            ("start_time", self.created),
            ("end_time", if p.end == 0 { -1 } else { p.end }),
            ("write_pause_ms", p.pause),
            ("snapshot_total_keys", p.keys),
            ("snapshot_processed_keys", if complete { p.keys } else { 0 }),
            ("incremental_lag_bytes", 0),
        ] {
            resp::bulk(out, Some(k.as_bytes()));
            resp::int(out, val);
        }
        for k in ["snapshot_progress_perc", "incremental_progress_perc"] {
            resp::bulk(out, Some(k.as_bytes()));
            let n = if complete { "100" } else { "0" };
            if v == RespVersion::Resp3 {
                out.extend_from_slice(format!(",{n}\r\n").as_bytes())
            } else {
                resp::bulk(out, Some(n.as_bytes()));
            }
        }
    }
}
impl Manager {
    fn register(&self, task: Task) -> io::Result<Arc<Task>> {
        let mut history = self.history.lock().unwrap();
        if history
            .front()
            .is_some_and(|t| t.progress.lock().unwrap().end == 0)
        {
            return Err(io::Error::other(
                "Another migration task is already in progress",
            ));
        }
        let task = Arc::new(task);
        history.truncate(31);
        history.push_front(task.clone());
        Ok(task)
    }
}
impl Cluster {
    pub(crate) fn bind_migration<E: EngineSource + Send + Sync + 'static>(
        self: &Arc<Self>,
        db: &Arc<E>,
    ) {
        let weak = Arc::downgrade(self);
        let db = Arc::downgrade(db);
        let _ = self.migration.run.set(Arc::new(move |task, stream| {
            let cluster = weak.upgrade().ok_or_else(invalid)?;
            db.upgrade()
                .ok_or_else(invalid)?
                .with_engine(|view| match stream {
                    None => cluster.import_slots(view, &task),
                    Some(stream) => cluster.export_slots(view, &task, stream),
                })
        }));
    }
    pub(super) fn migration_command(
        &self,
        a: Args<'_>,
        v: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        if a.len() < 4 {
            resp::wrong_arity(out, b"cluster|migration");
            return Ok(());
        }
        let op = a.at(2);
        let status = op.eq_ignore_ascii_case(b"STATUS");
        if !status && self.scoped_offset().is_some() {
            fail(out, "Slot transfer cannot run inside EXEC");
            return Ok(());
        }
        if op.eq_ignore_ascii_case(b"IMPORT") {
            match self.start_import(a) {
                Ok(t) => {
                    resp::bulk(out, Some(t.id.as_bytes()));
                }
                Err(e) => fail(out, &e.to_string()),
            }
            return Ok(());
        }
        if !status && !op.eq_ignore_ascii_case(b"CANCEL") {
            fail(out, "syntax error");
            return Ok(());
        }
        let id = match a.len() {
            4 if a.at(3).eq_ignore_ascii_case(b"ALL") => None,
            5 if a.at(3).eq_ignore_ascii_case(b"ID") => Some(a.at(4)),
            _ => {
                fail(out, "syntax error");
                return Ok(());
            }
        };
        let history = self.migration.history.lock().unwrap();
        let tasks = history
            .iter()
            .filter(|t| id.is_none_or(|id| id == t.id.as_bytes()));
        if status {
            array(out, tasks.clone().count());
            for t in tasks {
                t.reply(v, out);
            }
        } else {
            let mut count = 0;
            for t in tasks {
                let mut p = t.progress.lock().unwrap();
                if p.end == 0 && !p.committing && !p.canceled {
                    p.canceled = true;
                    count += 1;
                }
            }
            resp::int(out, count)
        }
        Ok(())
    }
    fn start_import(&self, a: Args<'_>) -> io::Result<Arc<Task>> {
        if !(5..=32771).contains(&a.len()) || a.len().is_multiple_of(2) {
            return Err(invalid());
        }
        let number = |i| {
            std::str::from_utf8(a.at(i))
                .ok()
                .and_then(|s| s.parse().ok())
                .ok_or_else(invalid)
        };
        let mut ranges = (3..a.len())
            .step_by(2)
            .map(|i| Ok((number(i)?, number(i + 1)?)))
            .collect::<io::Result<Vec<_>>>()?;
        check_ranges(&mut ranges)?;
        let s = self.state.lock().unwrap();
        let n = s.owner(ranges[0].0).ok_or_else(invalid)?;
        let task = Task {
            id: crate::identity::new(),
            source: n.id.clone(),
            dest: s.own.id.clone(),
            peer: SocketAddr::new(n.address.ip(), n.bus),
            ranges,
            import: true,
            created: now(),
            progress: Mutex::default(),
        };
        task.validate(&s)?;
        drop(s);
        let run = self.migration.run.get().ok_or_else(invalid)?.clone();
        let task = self.migration.register(task)?;
        let t = task.clone();
        if let Err(e) = std::thread::Builder::new()
            .name("nazo-slot-import".into())
            .spawn(move || t.finish(run(t.clone(), None)))
        {
            task.finish(Err(io::Error::other(e.to_string())));
            return Err(e);
        }
        Ok(task)
    }
    pub(super) fn serve_migration(&self, mut stream: TcpStream) {
        let Some(run) = self.migration.run.get() else {
            return;
        };
        let Ok((task, probe)) = self.receive_task(&mut stream) else {
            return;
        };
        if probe {
            // A lost cutover acknowledgement may be replayed only for the
            // exact grant persisted alongside the source's slot assignment.
            let granted = task.granted(&self.state.lock().unwrap());
            let _ = stream.write_all(if granted { b"C" } else { b"N" });
        } else if let Ok(task) = self.migration.register(task) {
            task.finish(run(task.clone(), Some(stream)));
        }
    }
    fn receive_task(&self, stream: &mut TcpStream) -> io::Result<(Task, bool)> {
        let mut header = [0; 166];
        stream.read_exact(&mut header)?;
        let probe = &header[..4] == b"NZM?";
        if (!probe && &header[..4] != b"NZM1") || !self.valid_internal_secret(&header[4..44]) {
            return Err(invalid());
        }
        let id = |bytes: &[u8]| {
            if super::valid_node_id(bytes) {
                Ok(String::from_utf8(bytes.to_vec()).unwrap())
            } else {
                Err(invalid())
            }
        };
        let dest = id(&header[44..84])?;
        let source = id(&header[84..124])?;
        let task_id = id(&header[124..164])?;
        let count = u16::from_be_bytes([header[164], header[165]]) as usize;
        if count > super::SLOT_COUNT {
            return Err(invalid());
        }
        let mut data = vec![0; count * 4];
        stream.read_exact(&mut data)?;
        let mut ranges = data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&[a, b, c, d]| (u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d])))
            .collect::<Vec<_>>();
        check_ranges(&mut ranges)?;
        let s = self.state.lock().unwrap();
        let remote = s.nodes.get(&dest).ok_or_else(invalid)?;
        if stream.peer_addr()?.ip() != remote.address.ip() {
            return Err(invalid());
        }
        let task = Task {
            id: task_id,
            source,
            dest,
            ranges,
            peer: SocketAddr::new(remote.address.ip(), remote.bus),
            import: false,
            created: now(),
            progress: Mutex::default(),
        };
        if !probe {
            task.validate(&s)?;
        }
        Ok((task, probe))
    }
    fn export_slots(&self, db: &impl Engine, t: &Task, mut stream: TcpStream) -> io::Result<()> {
        // Copy before closing admission. If a writer raced this image, refresh it
        // under the fence before the importer is allowed to install anything.
        let image = transfer::capture(db, &t.ranges, None)?;
        send_image(&mut stream, &image)?;
        expect(&mut stream, b'R')?;
        self.follower.with_service_transition(|| {
            let paused = Instant::now();
            t.validate(&self.state.lock().unwrap())?;
            let latest = transfer::capture(db, &t.ranges, Some(&image))?;
            t.progress.lock().unwrap().keys =
                transfer::key_count(if latest.is_empty() { &image } else { &latest })?;
            t.commit()?;
            send_image(&mut stream, &latest)?;
            expect(&mut stream, b'D')?;
            {
                let mut s = self.state.lock().unwrap();
                t.validate(&s)?;
                t.assign_destination(&mut s);
                s.released_task = Some(t.id.clone());
                self.save(&mut s)?;
            }
            // Never resume as owner after authorizing cutover. Keep source data
            // until the destination explicitly confirms its durable topology.
            stream.write_all(b"C")?;
            expect(&mut stream, b'A')?;
            self.trim(db, &t.ranges)?;
            t.progress.lock().unwrap().pause = paused.elapsed().as_millis() as i64;
            Ok(())
        })
    }
    fn connect_task(&self, t: &Task, verb: &[u8; 4], timeout: Duration) -> io::Result<TcpStream> {
        let mut stream = TcpStream::connect_timeout(&t.peer, timeout)?;
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        stream.set_nodelay(true)?;
        let mut request = verb.to_vec();
        request.extend_from_slice(&self.internal_secret());
        for id in [&t.dest, &t.source, &t.id] {
            request.extend_from_slice(id.as_bytes())
        }
        request.extend_from_slice(&(t.ranges.len() as u16).to_be_bytes());
        for &(a, b) in &t.ranges {
            request.extend_from_slice(&a.to_be_bytes());
            request.extend_from_slice(&b.to_be_bytes())
        }
        stream.write_all(&request)?;
        Ok(stream)
    }
    // Only the ambiguous interval after D requires reconciliation. A recent
    // source restart can temporarily reject the cluster secret until gossip
    // converges. A negative reply is definitive and must never be retried.
    fn confirm_release(&self, t: &Task) -> io::Result<()> {
        let start = Instant::now();
        let interval = Duration::from_millis(100);
        while start.elapsed() < TIMEOUT {
            if let Ok(mut peer) = self.connect_task(t, b"NZM?", interval) {
                let mut reply = [0];
                if peer.read_exact(&mut reply).is_ok() {
                    return if reply == *b"C" {
                        Ok(())
                    } else {
                        Err(invalid())
                    };
                }
            }
            std::thread::sleep(interval);
        }
        Err(io::Error::other(
            "Cannot verify slot release; check both nodes before retrying",
        ))
    }
    fn import_slots(&self, db: &impl Engine, t: &Task) -> io::Result<()> {
        let mut stream = self.connect_task(t, b"NZM1", TIMEOUT)?;
        let image = receive_image(&mut stream)?;
        // Decode and validate before asking the source to pause writers.
        let slots = super::slot_mask(&t.ranges).ok_or_else(invalid)?;
        let mut prepared = transfer::prepare(&slots, &image)?;
        t.commit()?;
        stream.write_all(b"R")?;
        let refresh = receive_image(&mut stream)?;
        if !refresh.is_empty() {
            prepared = transfer::prepare(&slots, &refresh)?;
        }
        self.follower.with_service_transition(|| {
            t.validate(&self.state.lock().unwrap())?;
            t.progress.lock().unwrap().keys = prepared.count();
            prepared.install(db)?;
            stream.write_all(b"D")?;
            let confirmed = expect(&mut stream, b'C').is_ok();
            if !confirmed {
                self.confirm_release(t)?;
            }
            let mut s = self.state.lock().unwrap();
            s.check_persistence()?;
            if s.own.id != t.dest
                || s.own.master.is_some()
                || t.slots().any(|slot| {
                    s.owner(slot)
                        .is_none_or(|n| n.id != t.source && n.id != t.dest)
                })
            {
                return Err(invalid());
            }
            s.epoch = s.latest_epoch().checked_add(1).ok_or_else(invalid)?;
            s.own.epoch = s.epoch;
            t.assign_destination(&mut s);
            self.save(&mut s)?;
            drop(s);
            if confirmed {
                // Our topology is committed. A lost acknowledgement keeps the
                // source copy, but must not suppress the new epoch broadcast.
                let _ = stream.write_all(b"A");
            }
            Ok(())
        })?;
        // Publish the new epoch to third-party routers before reporting
        // completion, just as a promoted primary announces its new slots.
        super::bus::broadcast(self, 1, &[], false)
    }
}
fn expect(stream: &mut TcpStream, code: u8) -> io::Result<()> {
    let mut byte = [0];
    stream.read_exact(&mut byte)?;
    if byte[0] != code {
        return Err(invalid());
    }
    Ok(())
}
fn send_image(stream: &mut TcpStream, image: &[u8]) -> io::Result<()> {
    stream.write_all(&(image.len() as u32).to_be_bytes())?;
    stream.write_all(image)
}
fn receive_image(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let mut len = [0; 4];
    stream.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > transfer::LIMIT {
        return Err(invalid());
    }
    let mut image = vec![0; len];
    stream.read_exact(&mut image)?;
    Ok(image)
}
