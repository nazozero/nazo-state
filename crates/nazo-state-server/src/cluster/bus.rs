use super::{Cluster, Node, State, pending::Effect};
use crate::native_io::{self, Poller, raw_socket};
use std::{
    collections::BTreeSet,
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
const HEADER: usize = 2256;
const GOSSIP: usize = 104;
#[path = "bus/lifecycle.rs"]
mod lifecycle;
pub(super) use lifecycle::Owner;
#[path = "bus/wire.rs"]
mod wire;
use wire::Wire;
#[cfg(test)]
#[path = "bus/demotion_tests.rs"]
mod demotion_tests;
#[cfg(test)]
#[path = "bus/launch_tests.rs"]
mod launch_tests;
#[cfg(test)]
#[path = "bus/lifecycle_bus_tests.rs"]
mod lifecycle_bus_tests;
#[cfg(test)]
#[path = "bus/update_tests.rs"]
mod update_tests;
fn u16at(b: &[u8], i: usize) -> u16 {
    u16::from_be_bytes(b[i..i + 2].try_into().unwrap())
}
fn u64at(b: &[u8], i: usize) -> u64 {
    u64::from_be_bytes(b[i..i + 8].try_into().unwrap())
}
fn put16(b: &mut [u8], i: usize, n: u16) {
    b[i..i + 2].copy_from_slice(&n.to_be_bytes());
}
fn text(b: &[u8]) -> &str {
    let n = b.iter().position(|b| *b == 0).unwrap_or(b.len());
    std::str::from_utf8(&b[..n]).unwrap_or("")
}
fn nodeid(b: &[u8]) -> Option<String> {
    let s = std::str::from_utf8(b).ok()?;
    (s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())).then(|| s.to_owned())
}
fn flags(n: &Node) -> u16 {
    (if n.master.is_some() { 2 } else { 1 }) | if n.failed { 8 } else { 0 }
}
fn packet(cluster: &Cluster, kind: u16, gossip: bool) -> io::Result<Vec<u8>> {
    let offset = cluster.offset();
    let mut s = cluster.state.lock().unwrap();
    s.check_persistence()?;
    let paused = s.paused_until.is_some_and(|until| until > Instant::now());
    let offset = if paused {
        s.paused_offset.unwrap_or(offset)
    } else {
        offset
    };
    s.sent += 1;
    let count = if gossip { s.nodes.len() } else { 0 };
    let extensions = matches!(kind, 0..=2);
    let mut out = vec![0; HEADER + count * GOSSIP + usize::from(extensions) * 96];
    let total = out.len() as u32;
    out[..4].copy_from_slice(b"RCmb");
    out[4..8].copy_from_slice(&total.to_be_bytes());
    put16(&mut out, 8, 1);
    put16(&mut out, 10, s.own.address.port());
    put16(&mut out, 12, kind);
    put16(&mut out, 14, count as u16);
    out[16..24].copy_from_slice(&s.epoch.to_be_bytes());
    out[24..32].copy_from_slice(&s.own.epoch.to_be_bytes());
    out[32..40].copy_from_slice(&(offset as u64).to_be_bytes());
    out[40..80].copy_from_slice(s.own.id.as_bytes());
    out[80..2128].copy_from_slice(&s.own.slots);
    if let Some(master) = &s.own.master {
        out[2128..2168].copy_from_slice(master.as_bytes());
    }
    let ip = s.own.address.ip().to_string();
    out[2168..2168 + ip.len()].copy_from_slice(ip.as_bytes());
    put16(&mut out, 2248, s.own.bus);
    put16(&mut out, 2250, flags(&s.own));
    out[2252] = u8::from(!s.healthy(cluster.timeout));
    if paused {
        out[2253] |= 1;
    }
    if extensions {
        put16(&mut out, 2214, 2);
        out[2253] |= 4;
        let start = HEADER + count * GOSSIP;
        for (at, kind, value) in [
            (start, 3, s.own.shard_id.as_bytes()),
            (start + 48, 4, s.internal_secret.as_slice()),
        ] {
            out[at..at + 4].copy_from_slice(&48_u32.to_be_bytes());
            put16(&mut out, at + 4, kind);
            out[at + 8..at + 48].copy_from_slice(value);
        }
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as u32;
    if gossip {
        for (i, n) in s.nodes.values().enumerate() {
            let at = HEADER + i * GOSSIP;
            out[at..at + 40].copy_from_slice(n.id.as_bytes());
            out[at + 44..at + 48].copy_from_slice(&now.to_be_bytes());
            let ip = n.address.ip().to_string();
            out[at + 48..at + 48 + ip.len()].copy_from_slice(ip.as_bytes());
            put16(&mut out, at + 94, n.address.port());
            put16(&mut out, at + 96, n.bus);
            put16(
                &mut out,
                at + 98,
                flags(n)
                    | if n.last.elapsed() > cluster.timeout {
                        4
                    } else {
                        0
                    },
            );
        }
    }
    Ok(out)
}
fn receive(stream: &mut impl Read) -> io::Result<Vec<u8>> {
    let mut first = [0; 8];
    stream.read_exact(&mut first)?;
    if &first[..4] != b"RCmb" {
        return Err(io::Error::other("invalid cluster bus signature"));
    }
    let size = u32::from_be_bytes(first[4..].try_into().unwrap()) as usize;
    if !(HEADER..=crate::resp::MAX_FRAME).contains(&size) {
        return Err(io::Error::other("cluster bus message size exceeded"));
    }
    let mut bytes = vec![0; size];
    bytes[..8].copy_from_slice(&first);
    stream.read_exact(&mut bytes[8..])?;
    if u16at(&bytes, 8) != 1 {
        return Err(io::Error::other("unsupported cluster bus version"));
    }
    Ok(bytes)
}
#[derive(Default)]
struct PingExtensions {
    shard_id: Option<String>,
    secret: Option<[u8; 40]>,
}
fn ping_extensions(bytes: &[u8]) -> io::Result<PingExtensions> {
    let mut at = HEADER + usize::from(u16at(bytes, 14)) * GOSSIP;
    if at > bytes.len() {
        return Err(io::Error::other("invalid gossip count"));
    }
    let mut result = PingExtensions::default();
    if bytes[2253] & 4 != 0 {
        for _ in 0..u16at(bytes, 2214) {
            let header = bytes
                .get(at..at + 8)
                .ok_or_else(|| io::Error::other("truncated cluster extension"))?;
            let length = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
            if length < 8 || !length.is_multiple_of(8) {
                return Err(io::Error::other("invalid cluster extension length"));
            }
            let end = at
                .checked_add(length)
                .filter(|&end| end <= bytes.len())
                .ok_or_else(|| io::Error::other("truncated cluster extension"))?;
            let data = &bytes[at + 8..end];
            match u16at(header, 4) {
                3 => {
                    result.shard_id = Some(
                        nodeid(data).ok_or_else(|| io::Error::other("invalid cluster shard ID"))?,
                    )
                }
                4 => {
                    result.secret = Some(
                        data.try_into()
                            .map_err(|_| io::Error::other("invalid cluster secret length"))?,
                    )
                }
                _ => {}
            }
            at = end;
        }
    }
    if at != bytes.len() {
        return Err(io::Error::other("invalid cluster ping length"));
    }
    Ok(result)
}
#[derive(Clone, Copy, PartialEq)]
enum Acceptance {
    Background,
    Reply,
    Quiesced,
}

/// A drained transition must not reopen admission onto an incomplete routing
/// publication. Declare this owner before the state guard so an unwind drops
/// that guard before this destructor locks the state again.
pub(super) struct RoutingPublication<'a> {
    pub(super) cluster: &'a Cluster,
    pub(super) armed: bool,
}

impl Drop for RoutingPublication<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.cluster
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .fenced = true;
        }
    }
}

/// Predict from a private copy before publishing any part of an observation.
/// Steady heartbeats avoid the copy, and remote-only changes never drain local
/// commands. UPDATE's target can differ from its header's sender.
fn changes_local_routes(state: &State, node: &Node, kind: u16, bytes: &[u8]) -> bool {
    let topology = state.nodes.get(&node.id).is_none_or(|previous| {
        previous.epoch != node.epoch
            || previous.master != node.master
            || previous.slots != node.slots
    });
    let update = kind == 7 && bytes.len() == HEADER + 2096;
    if !topology && !update {
        return false;
    }
    let local = state
        .own
        .master
        .as_ref()
        .and_then(|id| state.nodes.get(id))
        .map_or(state.own.slots.as_slice(), |master| master.slots.as_slice());
    let touches = |bitmap: &[u8]| {
        bitmap.iter().zip(local).any(|(a, b)| a & b != 0)
            || state
                .importing
                .keys()
                .any(|slot| bitmap[usize::from(*slot) / 8] & (1 << (slot % 8)) != 0)
    };
    let local_peer = |id: &str| {
        state.own.master.as_deref() == Some(id)
            || state
                .nodes
                .get(id)
                .is_some_and(|peer| peer.master.is_none() && touches(&peer.slots))
    };
    let header_local = topology
        && state
            .nodes
            .get(&node.id)
            .is_none_or(|previous| previous.epoch <= node.epoch)
        && (local_peer(&node.id) || node.master.is_none() && touches(&node.slots));
    let update_local = update
        && (touches(&bytes[HEADER + 48..])
            || nodeid(&bytes[HEADER + 8..HEADER + 48]).is_some_and(|target| local_peer(&target)));
    if !header_local && !update_local {
        return false;
    }
    let mut next = state.clone();
    let changed = next.observe(node.clone());
    if update
        && let Some(target) = nodeid(&bytes[HEADER + 8..HEADER + 48])
        && let Some(mut target) = next.nodes.get(&target).cloned()
        && target.epoch < u64at(bytes, HEADER)
    {
        target.epoch = u64at(bytes, HEADER);
        target.master = None;
        target.slots = bytes[HEADER + 48..].to_vec();
        next.observe(target);
    }
    if changed || update {
        next.refresh();
    }
    if state.own.slots != next.own.slots || state.own.master != next.own.master {
        return true;
    }
    let served = |view: &State, owner: Option<&String>| {
        owner.is_some_and(|owner| {
            owner == &view.own.id || view.own.master.as_deref() == Some(owner.as_str())
        })
    };
    state
        .owners
        .iter()
        .zip(&next.owners)
        .enumerate()
        .any(|(slot, (before, after))| {
            before != after
                && (served(state, before.as_ref())
                    || served(&next, after.as_ref())
                    || state.importing.contains_key(&(slot as u16)))
        })
}

fn last_slot(node: &Node) -> Option<u16> {
    node.slots
        .iter()
        .rposition(|byte| *byte != 0)
        .map(|byte| (byte * 8 + node.slots[byte].ilog2() as usize) as u16)
}

fn accept(cluster: &Cluster, bytes: &[u8], remote: SocketAddr) -> io::Result<u16> {
    accept_with(cluster, bytes, remote, Acceptance::Background)
}

fn accept_with(
    cluster: &Cluster,
    bytes: &[u8],
    remote: SocketAddr,
    acceptance: Acceptance,
) -> io::Result<u16> {
    let kind = u16at(bytes, 12);
    if !matches!(kind, 0..=8 | 10) {
        return Err(io::Error::other("unsupported cluster bus message type"));
    }
    let extensions = if matches!(kind, 0..=2) {
        ping_extensions(bytes)?
    } else {
        PingExtensions::default()
    };
    let id = nodeid(&bytes[40..80]).ok_or_else(|| io::Error::other("invalid cluster sender"))?;
    let ip = text(&bytes[2168..2214]).parse().unwrap_or(remote.ip());
    let address = SocketAddr::new(ip, u16at(bytes, 10));
    let bus = u16at(bytes, 2248);
    let epoch = u64at(bytes, 24);
    if bus == 0 || address.port() == 0 {
        return Err(io::Error::other("invalid cluster sender address"));
    }
    let master = nodeid(&bytes[2128..2168]);
    let mut follow = None;
    let mut publication = RoutingPublication {
        cluster,
        armed: false,
    };
    {
        let mut s = cluster.state.lock().unwrap();
        s.check_persistence()?;
        if id == s.own.id {
            s.received += 1;
            return Ok(kind);
        }
        if !s.nodes.contains_key(&id) && s.nodes.len() >= 1023 {
            s.received += 1;
            return Err(io::Error::other("cluster node limit"));
        }
        let node = Node {
            id: id.clone(),
            shard_id: extensions
                .shard_id
                .or_else(|| s.nodes.get(&id).map(|node| node.shard_id.clone()))
                .unwrap_or_else(crate::identity::new),
            address,
            bus,
            epoch,
            offset: u64at(bytes, 32) as i64,
            slots: bytes[80..2128].to_vec(),
            last: Instant::now(),
            master,
            failed: false,
        };
        if acceptance != Acceptance::Quiesced && changes_local_routes(&s, &node, kind, bytes) {
            if acceptance == Acceptance::Reply {
                // This caller can own admission/history itself. Reject before
                // mutation rather than wait for that same ownership or report
                // success based on an unreserved future background request.
                return Err(io::Error::other(
                    "local topology change requires background admission",
                ));
            }
            drop(s);
            return cluster.follower.with_service_transition(|| {
                // Reparse and revalidate against the state current after the
                // drain: no successor, epoch or role decision survives it.
                accept_with(cluster, bytes, remote, Acceptance::Quiesced)
            });
        }
        let owned_slots = s.own.master.is_none() && s.own.slots.iter().any(|byte| *byte != 0);
        // UPDATE can carry two different claimants. A local route change has
        // already drained admission and rechecked live state here; no witness
        // survives that boundary. Resolve its owner after both observations.
        let mut departing_slot = (kind == 7 && owned_slots)
            .then(|| last_slot(&s.own))
            .flatten();
        s.received += 1;
        if let Some(secret) = extensions.secret {
            s.internal_secret = s.internal_secret.min(secret);
        }
        publication.armed = acceptance == Acceptance::Quiesced;
        let header_changed = s.observe(node);
        let mut changed = header_changed;
        #[cfg(test)]
        demotion_tests::after_observation_if_armed();
        s.epoch = s.epoch.max(u64at(bytes, 16)).max(epoch);
        if bytes[2253] & 1 != 0
            && s.own.master.as_deref() == Some(&id)
            && let Some(manual) = s.manual.as_mut()
        {
            manual.master_offset.get_or_insert(u64at(bytes, 32) as i64);
        }
        if matches!(kind, 0..=2) {
            let n = usize::from(u16at(bytes, 14));
            if n > (bytes.len() - HEADER) / GOSSIP {
                return Err(io::Error::other("invalid gossip count"));
            }
            let reporter = s
                .nodes
                .get(&id)
                .is_some_and(|n| n.master.is_none() && n.slots.iter().any(|b| *b != 0));
            for row in bytes[HEADER..HEADER + n * GOSSIP].as_chunks::<GOSSIP>().0 {
                if reporter && let Some(target) = nodeid(&row[..40]) {
                    let reports = s.reports.entry(target).or_default();
                    if u16at(row, 98) & 12 != 0 {
                        reports.insert(id.clone());
                    } else {
                        reports.remove(&id);
                    }
                }
                if let Some(id) = nodeid(&row[..40])
                    && id != s.own.id
                    && !s.nodes.contains_key(&id)
                    && let Ok(ip) = text(&row[48..94]).parse()
                {
                    let port = u16at(row, 96);
                    if port != 0 {
                        s.seeds.insert(SocketAddr::new(ip, port));
                    }
                }
            }
        }
        if kind == 3
            && bytes.len() == HEADER + 40
            && let Some(target) = nodeid(&bytes[HEADER..])
            && let Some(node) = s.nodes.get_mut(&target)
        {
            node.failed = true;
        }
        if kind == 7
            && bytes.len() == HEADER + 2096
            && let Some(target) = nodeid(&bytes[HEADER + 8..HEADER + 48])
        {
            let update_epoch = u64at(bytes, HEADER);
            if let Some(mut node) = s.nodes.get(&target).cloned()
                && node.epoch < update_epoch
            {
                node.epoch = update_epoch;
                node.master = None;
                node.slots = bytes[HEADER + 48..].to_vec();
                s.epoch = s.epoch.max(update_epoch);
                // If the header left some local slots, the payload may be
                // the observation that takes the last one. If the header
                // already emptied this primary, retain its witness because
                // the payload can reassign that slot again.
                if owned_slots && let Some(slot) = last_slot(&s.own) {
                    departing_slot = Some(slot);
                }
                changed |= s.observe(node);
            }
            cluster.save(&mut s)?;
        }
        if changed {
            // Preserve the existing header publication. A payload-only
            // change was already saved by the UPDATE path above.
            if header_changed {
                cluster.save(&mut s)?;
            }
            if owned_slots
                && s.own.slots.iter().all(|byte| *byte == 0)
                && let Some(successor) = if kind == 7 {
                    departing_slot.and_then(|slot| s.owner(slot))
                } else {
                    s.nodes.get(&id)
                }
                .filter(|node| node.master.is_none())
                .cloned()
            {
                s.own.master = Some(successor.id.clone());
                s.own.shard_id = successor.shard_id;
                s.own.epoch = successor.epoch;
                s.own.slots = successor.slots;
                s.election = None;
                s.manual = None;
                s.paused_until = None;
                s.paused_offset = None;
                cluster.save(&mut s)?;
                follow = Some(successor.address);
            }
        }
    }
    if let Some(address) = follow {
        cluster.follower.configure(Some(address))?;
    }
    // Every required save and role configuration is complete. The remaining
    // message handling cannot leave this routing publication half-configured.
    publication.armed = false;
    if kind == 8 {
        cluster.pause_for(&id);
    }
    if kind == 5 && !cluster.vote(&id, u64at(bytes, 16), bytes[2253] & 2 != 0)? {
        return Ok(u16::MAX);
    }
    if kind == 6 {
        cluster.voted(&id, u64at(bytes, 16));
    }
    if matches!(kind, 4 | 10) {
        if bytes.len() < HEADER + 8 {
            return Err(io::Error::other("truncated cluster publish"));
        }
        let channel = u32::from_be_bytes(bytes[HEADER..HEADER + 4].try_into().unwrap()) as usize;
        let payload =
            u32::from_be_bytes(bytes[HEADER + 4..HEADER + 8].try_into().unwrap()) as usize;
        if channel.checked_add(payload) != Some(bytes.len() - HEADER - 8) {
            return Err(io::Error::other("invalid cluster publish length"));
        }
        let data = &bytes[HEADER + 8..];
        let broker = if kind == 10 {
            &cluster.shards
        } else {
            &cluster.broker
        };
        broker.publish(&data[..channel], &data[channel..]);
    }
    Ok(kind)
}

// These callers may still own a command's Exclusive and primary history.
// They must never enter the background transition and wait for themselves.
fn accept_reply(cluster: &Cluster, bytes: &[u8], remote: SocketAddr) -> io::Result<u16> {
    accept_with(cluster, bytes, remote, Acceptance::Reply)
}
struct IncomingSlot(Arc<AtomicUsize>);

impl Drop for IncomingSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

struct OutgoingTarget {
    running: Arc<Mutex<BTreeSet<SocketAddr>>>,
    target: SocketAddr,
}

impl Drop for OutgoingTarget {
    fn drop(&mut self) {
        // Cleanup must also work while the worker is unwinding.
        self.running
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .remove(&self.target);
    }
}

fn spawn_worker(
    name: &'static str,
    work: impl FnOnce() + Send + 'static,
) -> io::Result<thread::JoinHandle<()>> {
    #[cfg(test)]
    launch_tests::reject_if_armed(name)?;
    #[cfg(test)]
    demotion_tests::reject_manager_if_armed(name)?;
    thread::Builder::new().name(name.into()).spawn(work)
}

fn spawn_incoming(
    launch: lifecycle::Launcher<'_>,
    active: &Arc<AtomicUsize>,
    work: impl FnOnce() + Send + 'static,
) -> io::Result<Option<thread::JoinHandle<()>>> {
    if active.fetch_add(1, Ordering::AcqRel) >= 128 {
        active.fetch_sub(1, Ordering::AcqRel);
        return Ok(None);
    }
    let reservation = IncomingSlot(active.clone());
    launch
        .spawn("nazo-cluster-link", move || {
            let _reservation = reservation;
            work();
        })
        .map(Some)
}

fn spawn_outgoing<F: FnOnce() + Send + 'static>(
    launch: lifecycle::Launcher<'_>,
    running: &Arc<Mutex<BTreeSet<SocketAddr>>>,
    target: SocketAddr,
    work: impl FnOnce() -> F,
) -> io::Result<Option<thread::JoinHandle<()>>> {
    if !running.lock().unwrap().insert(target) {
        return Ok(None);
    }
    let reservation = OutgoingTarget {
        running: running.clone(),
        target,
    };
    let work = work();
    launch
        .spawn("nazo-cluster-ping", move || {
            let _reservation = reservation;
            work();
        })
        .map(Some)
}

pub(super) fn start(cluster: &Arc<Cluster>) -> io::Result<()> {
    cluster.bus.check()?;
    let address = {
        let s = cluster.state.lock().unwrap();
        SocketAddr::new(s.own.address.ip(), s.own.bus)
    };
    let listener = TcpListener::bind(address)?;
    start_with_listener(cluster, listener)
}

fn start_with_listener(cluster: &Arc<Cluster>, listener: TcpListener) -> io::Result<()> {
    let address = listener.local_addr()?;
    let (wake, stopped) = crate::admission::wake_pair()?;
    // Neither manager may observe a ready runtime until both spawns succeed.
    // On either spawn error these senders drop: an already spawned manager
    // exits before upgrading Cluster, and the accept manager drops listener.
    let (activate_accept, ready_accept) = std::sync::mpsc::channel::<()>();
    let (activate_gossip, ready_gossip) = std::sync::mpsc::channel::<()>();
    let (initialized, ready) = std::sync::mpsc::channel::<io::Result<()>>();
    let mut startup = cluster.bus.begin_start(wake)?;
    let result = (|| {
        let weak = Arc::downgrade(cluster);
        let owner = cluster.bus.clone();
        startup.spawn("nazo-cluster-accept", move || {
            let _panic = owner.panic_guard();
            // Close ready on setup unwind before waiting for Startup's gate.
            let initialized = initialized;
            // Poller is created and destroyed on its native owner; no backend
            // is required to be Send. Report setup failure before activation.
            let source = match AcceptSource::new(listener, stopped) {
                Ok(source) => source,
                Err(error) => {
                    let _ = initialized.send(Err(error));
                    return;
                }
            };
            if initialized.send(Ok(())).is_ok() && ready_accept.recv().is_ok() {
                let _ = accept_loop(source, weak, &owner);
            }
        })?;
        ready
            .recv()
            .map_err(|_| io::Error::other("cluster accept setup was cancelled"))??;
        let weak = Arc::downgrade(cluster);
        let owner = cluster.bus.clone();
        startup.spawn("nazo-cluster-gossip", move || {
            let _panic = owner.panic_guard();
            if ready_gossip.recv().is_ok() {
                let _ = gossip_loop(address, weak, &owner);
            }
        })
    })();
    drop(startup);
    let result = result
        .and_then(|()| {
            activate_gossip
                .send(())
                .and_then(|()| activate_accept.send(()))
                .map_err(|_| io::Error::other("cluster bus startup was cancelled"))
        })
        .and_then(|()| cluster.bus.check());
    drop(activate_accept);
    drop(activate_gossip);
    if let Err(error) = result {
        // Both handles, including partial startup, already belong to Owner.
        // Activation channels close before joining and no spawn gate is held.
        return match cluster.bus.rollback_start() {
            Ok(()) => Err(error),
            Err(cleanup) => Err(io::Error::other(format!("{error}; cleanup: {cleanup}"))),
        };
    }
    Ok(())
}

struct AcceptSource {
    // Registered sources must outlive Poller::drop on every return and unwind.
    poll: Poller,
    listener: TcpListener,
    _stopped: crate::admission::WakeStream,
}

impl AcceptSource {
    fn new(listener: TcpListener, stopped: crate::admission::WakeStream) -> io::Result<Self> {
        listener.set_nonblocking(true)?;
        let mut poll = Poller::new(2)?;
        poll.add(raw_socket(&listener), 0, native_io::READ)?;
        poll.add(raw_socket(&stopped), 1, native_io::READ)?;
        Ok(Self {
            poll,
            listener,
            _stopped: stopped,
        })
    }
}

fn accept_loop(
    mut source: AcceptSource,
    weak: Weak<Cluster>,
    owner: &Arc<Owner>,
) -> io::Result<()> {
    let active = Arc::new(AtomicUsize::new(0));
    loop {
        owner.check()?;
        #[cfg(test)]
        if let Some(entered) = owner.accept_wait.lock().unwrap().take() {
            let _ = entered.send(());
        }
        let count = match source.poll.wait(-1) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if source
            .poll
            .events()
            .take(count)
            .any(|(index, _)| index == 1)
        {
            return Ok(());
        }
        owner.check()?;
        let (stream, peer) = match source.listener.accept() {
            Ok(accepted) => accepted,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
            Err(error) if native_io::accept_retry(&error) => continue,
            Err(error) if native_io::resource_pressure(&error) => {
                owner.pause(Duration::from_millis(10))?;
                continue;
            }
            Err(_) => continue,
        };
        // Windows may inherit nonblocking state from the listening socket.
        if stream.set_nonblocking(false).is_err() {
            continue;
        }
        let Some(cluster) = weak.upgrade() else {
            return Ok(());
        };
        let _ = owner.spawn_dynamic(|launch| {
            spawn_incoming(launch, &active, move || {
                let _ = incoming_loop(stream, peer, cluster);
            })
        });
    }
}

fn incoming_loop(stream: TcpStream, peer: SocketAddr, cluster: Arc<Cluster>) -> io::Result<()> {
    let mut stream = Wire::new(stream, &cluster.bus)?;
    stream.timeouts(Duration::from_secs(3), Duration::from_secs(3))?;
    loop {
        let bytes = receive(&mut stream)?;
        stream.check()?;
        let kind = accept(&cluster, &bytes, peer)?;
        stream.check()?;
        if matches!(kind, 0 | 2 | 5 | 8) {
            stream.write_all(&packet(
                &cluster,
                if kind == 5 {
                    6
                } else if kind == 8 {
                    0
                } else {
                    1
                },
                kind != 5,
            )?)?;
        }
    }
}

fn gossip_loop(address: SocketAddr, weak: Weak<Cluster>, owner: &Arc<Owner>) -> io::Result<()> {
    let running = Arc::new(Mutex::new(BTreeSet::new()));
    loop {
        owner.check()?;
        let Some(cluster) = weak.upgrade() else {
            return Ok(());
        };
        let targets = {
            let s = cluster.state.lock().unwrap();
            s.seeds
                .iter()
                .copied()
                .chain(
                    s.nodes
                        .values()
                        .map(|n| SocketAddr::new(n.address.ip(), n.bus)),
                )
                .filter(|a| *a != address)
                .take(128)
                .collect::<BTreeSet<_>>()
        };
        for target in targets {
            owner.check()?;
            let _ = owner.spawn_dynamic(|launch| {
                spawn_outgoing(launch, &running, target, || {
                    let weak = weak.clone();
                    let owner = Arc::clone(owner);
                    move || {
                        let _ = outgoing_loop(target, weak, owner);
                    }
                })
            });
        }
        owner.check()?;
        if let Err(error) = cluster.progress() {
            owner.check()?;
            eprintln!("cluster election: {error}");
        }
        drop(cluster);
        owner.pause(Duration::from_millis(250))?;
    }
}

fn outgoing_loop(target: SocketAddr, weak: Weak<Cluster>, owner: Arc<Owner>) -> io::Result<()> {
    let mut stream = Wire::connect(&owner, &target, Duration::from_millis(500))?;
    stream.timeouts(Duration::from_secs(2), Duration::from_secs(2))?;
    let mut meet = true;
    loop {
        stream.check()?;
        let Some(cluster) = weak.upgrade() else {
            return Ok(());
        };
        stream.write_all(&packet(&cluster, if meet { 2 } else { 0 }, true)?)?;
        meet = false;
        let reply = receive(&mut stream)?;
        stream.check()?;
        let kind = accept(&cluster, &reply, target)?;
        stream.check()?;
        if matches!(kind, 0 | 2 | 5 | 8) {
            stream.write_all(&packet(
                &cluster,
                if kind == 5 {
                    6
                } else if kind == 8 {
                    0
                } else {
                    1
                },
                kind != 5,
            )?)?;
        }
        drop(cluster);
        owner.pause(Duration::from_millis(200))?;
    }
}
pub(super) fn publish(
    cluster: &Cluster,
    channel: &[u8],
    payload: &[u8],
    shard: bool,
) -> io::Result<()> {
    cluster.bus.check()?;
    if cluster.defer_effect(|| Effect::Publish {
        channel: channel.to_vec(),
        payload: payload.to_vec(),
        shard,
    }) {
        return Ok(());
    }
    let targets = {
        let s = cluster.state.lock().unwrap();
        s.nodes
            .values()
            .filter(|n| {
                !shard
                    || n.master.as_deref() == Some(s.own.id.as_str())
                    || s.own.master.as_deref() == Some(n.id.as_str())
            })
            .map(|n| SocketAddr::new(n.address.ip(), n.bus))
            .collect::<Vec<_>>()
    };
    let mut packet = packet(cluster, if shard { 10 } else { 4 }, false)?;
    packet.extend_from_slice(&(channel.len() as u32).to_be_bytes());
    packet.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    packet.extend_from_slice(channel);
    packet.extend_from_slice(payload);
    let len = packet.len() as u32;
    packet[4..8].copy_from_slice(&len.to_be_bytes());
    for target in targets {
        cluster.bus.check()?;
        if let Ok(mut socket) = Wire::connect(&cluster.bus, &target, Duration::from_millis(100)) {
            socket.write_timeout(Duration::from_millis(100))?;
            let _ = socket.write_all(&packet);
        }
    }
    Ok(())
}

pub(super) fn broadcast(
    cluster: &Cluster,
    kind: u16,
    payload: &[u8],
    force: bool,
) -> io::Result<()> {
    cluster.bus.check()?;
    if cluster.defer_effect(|| Effect::Broadcast {
        kind,
        payload: payload.to_vec(),
        force,
    }) {
        return Ok(());
    }
    let targets = {
        let s = cluster.state.lock().unwrap();
        s.nodes
            .values()
            .map(|n| SocketAddr::new(n.address.ip(), n.bus))
            .collect::<Vec<_>>()
    };
    let mut bytes = packet(cluster, kind, false)?;
    if force {
        bytes[2253] |= 2;
    }
    bytes.extend_from_slice(payload);
    let n = bytes.len() as u32;
    bytes[4..8].copy_from_slice(&n.to_be_bytes());
    for target in targets {
        cluster.bus.check()?;
        if let Ok(mut stream) = Wire::connect(&cluster.bus, &target, Duration::from_millis(100)) {
            stream.timeouts(Duration::from_millis(200), Duration::from_millis(200))?;
            if stream.write_all(&bytes).is_ok()
                && kind == 5
                && let Ok(reply) = receive(&mut stream)
            {
                stream.check()?;
                accept_reply(cluster, &reply, target)?;
            }
        }
    }
    Ok(())
}

pub(super) fn manual_start(cluster: &Cluster, target: SocketAddr) {
    if cluster.bus.check().is_err() {
        return;
    }
    if cluster.defer_effect(|| Effect::ManualStart(target)) {
        return;
    }
    let _ = (|| -> io::Result<()> {
        let mut stream = Wire::connect(&cluster.bus, &target, Duration::from_millis(100))?;
        stream.timeouts(Duration::from_millis(300), Duration::from_millis(300))?;
        stream.write_all(&packet(cluster, 8, false)?)?;
        for _ in 0..4 {
            let reply = receive(&mut stream)?;
            stream.check()?;
            let kind = accept_reply(cluster, &reply, target)?;
            if matches!(kind, 0 | 2) {
                stream.write_all(&packet(cluster, 1, true)?)?;
            }
            if reply[2253] & 1 != 0 {
                break;
            }
        }
        Ok(())
    })();
}
