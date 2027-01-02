//! Cluster slots and interoperable Redis cluster-bus membership.
mod bus;
#[cfg(test)]
#[path = "../tests/unit/cluster/election_tests.rs"]
mod election_tests;
pub(crate) mod failover;
#[cfg(test)]
#[path = "../tests/unit/cluster/health_tests.rs"]
mod health_tests;
mod links;
mod membership;
mod migration;
mod pending;
#[cfg(test)]
#[path = "../tests/unit/cluster/pending_tests.rs"]
mod pending_tests;
#[cfg(test)]
#[path = "../tests/unit/cluster/promotion_tests.rs"]
mod promotion_tests;
#[cfg(test)]
#[path = "../tests/unit/cluster/slot_tests.rs"]
mod slot_tests;
mod stats;
#[cfg(test)]
#[path = "../tests/support/cluster.rs"]
mod support;
mod transfer;
mod trim;
#[cfg(any(feature = "search", feature = "timeseries"))]
use crate::topology;
use crate::{
    engine::Engine,
    hash_slot::{SLOT_COUNT, slot},
    resp::{self, Args},
    resp_codec::RespVersion,
};
use nazo_state::{Codec, DecimalI64, pubsub::PubSub};
pub(crate) use pending::Pending;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
pub(crate) static CONFIG: OnceLock<Options> = OnceLock::new();
pub(crate) const CLUSTER_DOWN: &str = "-CLUSTERDOWN The cluster is down";
pub(crate) struct Options {
    pub bus_port: Option<u16>,
    pub protected: bool,
    pub file: PathBuf,
    pub timeout: Duration,
}

pub(crate) struct RouteKeys<'a> {
    names: Vec<&'a [u8]>,
    checked: usize,
    sharded: bool,
    writes: bool,
    #[cfg(feature = "search")]
    search: bool,
}
impl<'a> RouteKeys<'a> {
    pub(crate) fn empty() -> Self {
        Self {
            names: Vec::new(),
            checked: 0,
            sharded: false,
            writes: false,
            #[cfg(feature = "search")]
            search: false,
        }
    }
    pub(crate) fn command(a: Args<'a>) -> Self {
        let mut keys = Self::empty();
        keys.writes = crate::commands::replica_write(a);
        #[cfg(feature = "lua")]
        {
            keys.writes |=
                a.at(0).eq_ignore_ascii_case(b"EVAL") || a.at(0).eq_ignore_ascii_case(b"EVALSHA");
        }
        if a.at(0).eq_ignore_ascii_case(b"SPUBLISH") && a.len() == 3 {
            keys.names.push(a.at(1));
            keys.sharded = true;
        } else if a.at(0).eq_ignore_ascii_case(b"SSUBSCRIBE") && a.len() >= 2 {
            keys.names.extend(a.tail(1));
            keys.sharded = true;
        } else if let Ok(arguments) = crate::commands::key_arguments(a, 0) {
            keys.names
                .extend(arguments.into_iter().map(|(name, _)| name));
            keys.checked = keys.names.len();
        }
        #[cfg(feature = "search")]
        {
            keys.search = keys.names.is_empty() && crate::search_cluster::command(a.at(0));
        }
        keys
    }
    pub(crate) fn append(&mut self, mut other: Self) {
        if !self.sharded {
            self.checked += other.checked;
        }
        self.sharded |= other.sharded;
        self.writes |= other.writes;
        #[cfg(feature = "search")]
        {
            self.search |= other.search;
        }
        self.names.append(&mut other.names);
    }
}

pub(crate) enum Route {
    Local,
    Migration(Migration),
}

pub(crate) struct Migration {
    slot: u16,
    target: Option<SocketAddr>,
    keys: Vec<Vec<u8>>,
}
impl Migration {
    pub(crate) fn resolve(
        &self,
        mut present: impl FnMut(&[u8]) -> io::Result<bool>,
        out: &mut Vec<u8>,
    ) -> io::Result<Option<u16>> {
        let mut existing = 0;
        for key in &self.keys {
            if present(key)? {
                existing += 1;
            }
        }
        if existing != self.keys.len() {
            if let Some(target) = self.target.filter(|_| existing == 0) {
                resp::error(out, &format!("-ASK {} {target}", self.slot));
            } else {
                resp::error(
                    out,
                    "-TRYAGAIN Multiple keys request during rehashing of slot",
                );
            }
            return Ok(None);
        }
        Ok(Some(self.slot))
    }
}
#[derive(Clone)]
struct Node {
    id: String,
    shard_id: String,
    address: SocketAddr,
    bus: u16,
    epoch: u64,
    offset: i64,
    slots: Vec<u8>,
    last: Instant,
    master: Option<String>,
    failed: bool,
}
impl Node {
    fn is_slot_primary(&self) -> bool {
        self.master.is_none() && self.slots.iter().any(|&bits| bits != 0)
    }
}
#[derive(Clone)]
struct State {
    own: Node,
    internal_secret: [u8; 40],
    nodes: BTreeMap<String, Node>,
    seeds: BTreeSet<SocketAddr>,
    released_task: Option<String>,
    forgotten: BTreeMap<String, std::time::SystemTime>,
    importing: BTreeMap<u16, String>,
    migrating: BTreeMap<u16, String>,
    owners: Vec<Option<Arc<str>>>,
    unclaimed: BTreeSet<u16>,
    epoch: u64,
    voted_epoch: u64,
    election: Option<(u64, BTreeSet<String>, Instant)>,
    manual: Option<Manual>,
    paused_until: Option<Instant>,
    paused_offset: Option<i64>,
    reports: BTreeMap<String, BTreeSet<String>>,
    sent: u64,
    received: u64,
    fenced: bool,
}
#[derive(Clone)]
struct Manual {
    deadline: Instant,
    master_offset: Option<i64>,
}
pub(crate) struct Cluster {
    migration: migration::Manager,
    links: links::Links,
    state: Mutex<State>,
    file: PathBuf,
    timeout: Duration,
    broker: PubSub,
    shards: PubSub,
    _lock: std::fs::File,
    primary: Arc<crate::replication::primary::Primary>,
    follower: Arc<crate::replication::follower::Follower>,
}
fn valid_node_id(id: &[u8]) -> bool {
    id.len() == 40 && id.iter().all(u8::is_ascii_hexdigit)
}
fn slot_mask(ranges: &[(u16, u16)]) -> Option<[bool; SLOT_COUNT]> {
    let mut selected = [false; SLOT_COUNT];
    for &(first, last) in ranges {
        if first > last {
            return None;
        }
        selected
            .get_mut(usize::from(first)..=usize::from(last))?
            .fill(true);
    }
    Some(selected)
}
fn owns(node: &Node, slot: u16) -> bool {
    node.slots[usize::from(slot) / 8] & (1 << (slot % 8)) != 0
}
use crate::resp::array;
fn fail(out: &mut Vec<u8>, msg: &str) {
    out.extend_from_slice(b"-ERR ");
    resp::error(out, msg);
}
impl State {
    fn write_node(
        &self,
        text: &mut String,
        node: &Node,
        slots: &[(u16, u16, String)],
        timeout: Duration,
    ) {
        use std::fmt::Write;
        let local = node.id == self.own.id;
        let connected = local || node.last.elapsed() < timeout;
        let prefix = if local { "myself," } else { "" };
        let role = if node.master.is_some() {
            "slave"
        } else {
            "master"
        };
        let status = if node.failed {
            ",fail"
        } else if connected {
            ""
        } else {
            ",fail?"
        };
        let link = if connected {
            "connected"
        } else {
            "disconnected"
        };
        write!(
            text,
            "{} {}@{} {prefix}{role}{status} {} 0 0 {} {link}",
            node.id,
            node.address,
            node.bus,
            node.master.as_deref().unwrap_or("-"),
            node.epoch
        )
        .unwrap();
        if node.master.is_none() {
            for (first, last, owner) in slots {
                if owner == &node.id {
                    write!(text, " {first}").unwrap();
                    if first != last {
                        write!(text, "-{last}").unwrap();
                    }
                }
            }
        }
        if local {
            for (slot, id) in &self.migrating {
                write!(text, " [{slot}->-{id}]").unwrap();
            }
            for (slot, id) in &self.importing {
                write!(text, " [{slot}-<-{id}]").unwrap();
            }
        }
    }

    fn new_secret() -> io::Result<[u8; 40]> {
        let mut entropy = [0; 20];
        getrandom::fill(&mut entropy).map_err(io::Error::other)?;
        let mut internal_secret = [0; 40];
        const HEX: &[u8; 16] = b"0123456789abcdef";
        for (pair, byte) in internal_secret
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(entropy)
        {
            pair[0] = HEX[usize::from(byte >> 4)];
            pair[1] = HEX[usize::from(byte & 15)];
        }
        Ok(internal_secret)
    }
    /// Restore the same durable role and topology used by normal startup.
    fn restore(path: &std::path::Path, address: SocketAddr, bus_port: u16) -> io::Result<Self> {
        let mut nodes = BTreeMap::new();
        let internal_secret = Self::new_secret()?;
        let mut released_task = None;
        let mut forgotten: BTreeMap<String, std::time::SystemTime> = BTreeMap::new();
        let (own, epoch, voted_epoch) = match std::fs::read(path) {
            Ok(data) => {
                let mut own = None;
                let value: serde_json::Value =
                    serde_json::from_slice(&data).map_err(io::Error::other)?;
                released_task = value["released_task"].as_str().map(str::to_owned);
                if let Some(entries) = value.get("forgotten") {
                    forgotten =
                        serde_json::from_value(entries.clone()).map_err(io::Error::other)?;
                    forgotten.retain(|_, until| *until > std::time::SystemTime::now());
                }
                let epoch = value["epoch"]
                    .as_u64()
                    .ok_or_else(|| io::Error::other("invalid cluster epoch"))?;
                let voted_epoch = value["voted_epoch"]
                    .as_u64()
                    .ok_or_else(|| io::Error::other("invalid vote epoch"))?;
                for entry in value["nodes"]
                    .as_array()
                    .ok_or_else(|| io::Error::other("invalid cluster nodes"))?
                {
                    let id = entry["id"]
                        .as_str()
                        .filter(|id| valid_node_id(id.as_bytes()))
                        .ok_or_else(|| io::Error::other("invalid node id"))?
                        .to_owned();
                    let mut node = Node {
                        id: id.clone(),
                        shard_id: entry["shard_id"]
                            .as_str()
                            .filter(|id| valid_node_id(id.as_bytes()))
                            .ok_or_else(|| io::Error::other("invalid shard id"))?
                            .to_owned(),
                        address: entry["address"]
                            .as_str()
                            .and_then(|v| v.parse().ok())
                            .ok_or_else(|| io::Error::other("invalid node address"))?,
                        bus: entry["bus"]
                            .as_u64()
                            .and_then(|v| u16::try_from(v).ok())
                            .ok_or_else(|| io::Error::other("invalid node bus"))?,
                        epoch: entry["epoch"]
                            .as_u64()
                            .ok_or_else(|| io::Error::other("invalid node epoch"))?,
                        offset: 0,
                        slots: vec![0; SLOT_COUNT / 8],
                        last: Instant::now(),
                        master: match entry.get("master") {
                            Some(serde_json::Value::Null) => None,
                            Some(serde_json::Value::String(id)) => Some(id.clone()),
                            _ => return Err(io::Error::other("invalid node master")),
                        },
                        failed: false,
                    };
                    for slot in entry["slots"]
                        .as_array()
                        .ok_or_else(|| io::Error::other("invalid cluster slots"))?
                    {
                        let i = slot
                            .as_u64()
                            .filter(|n| *n < SLOT_COUNT as u64)
                            .ok_or_else(|| io::Error::other("invalid cluster slot"))?
                            as usize;
                        node.slots[i / 8] |= 1 << (i % 8);
                    }
                    if value["self"] == id {
                        node.address = address;
                        node.bus = bus_port;
                        own = Some(node);
                    } else {
                        nodes.insert(id, node);
                    }
                }
                (
                    own.ok_or_else(|| io::Error::other("missing local cluster node"))?,
                    epoch,
                    voted_epoch,
                )
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (
                Node {
                    id: crate::identity::new(),
                    shard_id: crate::identity::new(),
                    address,
                    bus: bus_port,
                    epoch: 0,
                    offset: 0,
                    slots: vec![0; SLOT_COUNT / 8],
                    last: Instant::now(),
                    master: None,
                    failed: false,
                },
                0,
                0,
            ),
            Err(e) => return Err(e),
        };
        Ok(Self {
            own,
            internal_secret,
            nodes,
            seeds: BTreeSet::new(),
            released_task,
            forgotten,
            importing: BTreeMap::new(),
            migrating: BTreeMap::new(),
            epoch,
            owners: vec![None; SLOT_COUNT],
            unclaimed: BTreeSet::new(),
            voted_epoch,
            election: None,
            manual: None,
            paused_until: None,
            paused_offset: None,
            reports: BTreeMap::new(),
            sent: 0,
            received: 0,
            fenced: false,
        })
    }
    fn nodes(&self) -> impl Iterator<Item = &Node> {
        std::iter::once(&self.own).chain(self.nodes.values())
    }
    fn slot_primaries(&self) -> impl Iterator<Item = &Node> {
        self.nodes().filter(|node| node.is_slot_primary())
    }
    fn refresh(&mut self) {
        let inherited = self
            .nodes()
            .filter_map(|node| {
                let master = self.nodes.get(node.master.as_ref()?).or_else(|| {
                    (node.master.as_deref() == Some(&self.own.id)).then_some(&self.own)
                })?;
                (node.shard_id != master.shard_id)
                    .then(|| (node.id.clone(), master.shard_id.clone()))
            })
            .collect::<Vec<_>>();
        for (id, shard_id) in inherited {
            if id == self.own.id {
                self.own.shard_id = shard_id;
            } else if let Some(node) = self.nodes.get_mut(&id) {
                node.shard_id = shard_id;
            }
        }
        let mut owners = vec![None; SLOT_COUNT];
        for n in self.nodes().filter(|n| n.master.is_none()) {
            let id: Arc<str> = Arc::from(n.id.as_str());
            for (slot, owner) in owners.iter_mut().enumerate() {
                if owns(n, slot as u16)
                    && owner
                        .as_ref()
                        .is_none_or(|(epoch, previous): &(u64, Arc<str>)| {
                            (*epoch, previous) < (n.epoch, &id)
                        })
                {
                    *owner = Some((n.epoch, Arc::clone(&id)));
                }
            }
        }
        let owners = owners
            .into_iter()
            .map(|v| v.map(|(_, id)| id))
            .collect::<Vec<_>>();
        self.unclaimed.retain(|slot| {
            let index = usize::from(*slot);
            owners[index].is_some() && owners[index] == self.owners[index]
        });
        self.owners = owners;
        if self.own.master.is_none() {
            self.own.slots.fill(0);
        }
        for node in self.nodes.values_mut().filter(|n| n.master.is_none()) {
            node.slots.fill(0);
        }
        for (slot, id) in self.owners.iter().enumerate() {
            if let Some(id) = id.as_deref() {
                let owner = if id == self.own.id {
                    &mut self.own
                } else {
                    self.nodes.get_mut(id).unwrap()
                };
                owner.slots[slot / 8] |= 1 << (slot % 8);
            }
        }
    }
    /// A peer's bitmap is a set of claims, not a replacement for locally
    /// acknowledged slot ownership. Keep a withdrawing owner until another
    /// primary claims the slot, as Redis does during a classic handoff.
    fn observe(&mut self, mut node: Node) -> bool {
        if let Some(old) = self.nodes.get_mut(&node.id)
            && old.epoch > node.epoch
        {
            old.last = node.last;
            return false;
        }
        if node.master.is_none() {
            let mut id = None;
            for slot in 0..SLOT_COUNT as u16 {
                let index = usize::from(slot);
                let byte = index / 8;
                let mask = 1 << (slot % 8);
                let same = self.owners[index].as_deref() == Some(node.id.as_str());
                if owns(&node, slot) {
                    if same {
                        self.unclaimed.remove(&slot);
                    } else if !self.importing.contains_key(&slot)
                        && (self.unclaimed.contains(&slot)
                            || self.owner(slot).is_none_or(|old| old.epoch < node.epoch))
                    {
                        if let Some(old) = self.owners[index].as_deref() {
                            if old == self.own.id {
                                self.own.slots[byte] &= !mask;
                            } else if let Some(old) = self.nodes.get_mut(old) {
                                old.slots[byte] &= !mask;
                            }
                        }
                        self.owners[index] = Some(Arc::clone(
                            id.get_or_insert_with(|| Arc::from(node.id.as_str())),
                        ));
                        self.unclaimed.remove(&slot);
                    } else {
                        node.slots[byte] &= !mask;
                    }
                } else if same {
                    node.slots[byte] |= mask;
                    self.unclaimed.insert(slot);
                }
            }
        }
        let changed = self.nodes.get(&node.id).is_none_or(|old| {
            old.address != node.address
                || old.shard_id != node.shard_id
                || old.bus != node.bus
                || old.epoch != node.epoch
                || old.slots != node.slots
                || old.master != node.master
        });
        self.nodes.insert(node.id.clone(), node);
        changed
    }
    fn assign_slot(&mut self, slot: u16, id: Arc<str>) {
        let index = usize::from(slot);
        let byte = index / 8;
        let mask = 1 << (slot % 8);
        self.own.slots[byte] &= !mask;
        for node in self.nodes.values_mut() {
            node.slots[byte] &= !mask;
        }
        let local = id.as_ref() == self.own.id;
        let node = if local {
            &mut self.own
        } else {
            self.nodes.get_mut(id.as_ref()).unwrap()
        };
        node.slots[byte] |= mask;
        self.owners[index] = Some(id);
        self.unclaimed.remove(&slot);
        // Only closing an import on this primary can generate a new epoch.
        // Foreign nodes advertise their own epochs; a local NODE assignment
        // must never invent an epoch on their behalf.
        if local && self.importing.remove(&slot).is_some() {
            let latest = self.latest_epoch();
            if self.own.epoch == 0 || self.own.epoch != latest {
                self.epoch = latest + 1;
                self.own.epoch = self.epoch;
            }
        }
    }
    fn latest_epoch(&self) -> u64 {
        self.nodes()
            .map(|node| node.epoch)
            .fold(self.epoch, u64::max)
    }
    fn owner(&self, slot: u16) -> Option<&Node> {
        let id = self.owners.get(usize::from(slot))?.as_deref()?;
        if id == self.own.id {
            Some(&self.own)
        } else {
            self.nodes.get(id)
        }
    }
    fn ranges(&self) -> Vec<(u16, u16, String)> {
        let mut ranges = Vec::new();
        for i in 0..SLOT_COUNT as u16 {
            if let Some(n) = self.owner(i) {
                if let Some((_, end, id)) = ranges.last_mut()
                    && *end + 1 == i
                    && id == &n.id
                {
                    *end = i;
                } else {
                    ranges.push((i, i, n.id.clone()));
                }
            }
        }
        ranges
    }
    fn quorum(&self) -> usize {
        self.slot_primaries().count() / 2 + 1
    }
    fn check_persistence(&self) -> io::Result<()> {
        if self.fenced {
            Err(io::Error::other(
                "cluster configuration publication failed; reopen the server",
            ))
        } else {
            Ok(())
        }
    }
    fn healthy(&self, timeout: Duration) -> bool {
        if self.fenced || self.covered() != SLOT_COUNT {
            return false;
        }
        // Primary slot bitmaps mirror owners after refresh/observe. Checking
        // their failure flags once is equivalent to looking up every slot owner.
        let mut primaries = 0_usize;
        let mut live = 0_usize;
        for node in self.slot_primaries() {
            primaries += 1;
            if node.id == self.own.id {
                live += 1;
            } else if node.failed {
                return false;
            } else if node.last.elapsed() < timeout {
                live += 1;
            }
        }
        live > primaries / 2
    }
    fn covered(&self) -> usize {
        self.owners.iter().filter(|o| o.is_some()).count()
    }
}
impl Cluster {
    #[cfg(any(feature = "search", feature = "timeseries", test))]
    pub(crate) fn routing_fenced(&self) -> bool {
        self.state_source().lock().unwrap().fenced
    }
    pub(crate) fn internal_secret(&self) -> [u8; 40] {
        self.state_source().lock().unwrap().internal_secret
    }
    pub(crate) fn valid_internal_secret(&self, supplied: &[u8]) -> bool {
        if supplied.len() != 40 {
            return false;
        }
        supplied
            .iter()
            .zip(self.internal_secret())
            .fold(0, |difference, (left, right)| difference | (left ^ right))
            == 0
    }
    #[cfg(feature = "search")]
    pub(crate) fn has_multiple_shards(&self) -> bool {
        let source = self.state_source();
        let state = source.lock().unwrap();
        state.slot_primaries().nth(1).is_some()
    }
    #[cfg(any(feature = "search", feature = "timeseries"))]
    pub(crate) fn query_topology(&self) -> Option<topology::Topology> {
        let source = self.state_source();
        let state = source.lock().unwrap();
        (!state.fenced).then(|| Self::primary_topology(&state))
    }
    #[cfg(any(feature = "search", feature = "timeseries"))]
    fn primary_topology(state: &State) -> topology::Topology {
        let shards = state
            .slot_primaries()
            .map(|node| topology::Shard {
                id: node.id.clone(),
                address: node.address,
                password: Vec::new(),
            })
            .collect();
        topology::Topology {
            own: state.own.id.clone(),
            shards,
        }
    }
    /// Search reads the published slot table directly on every request. Keep
    /// discontinuous ranges together under the same primary's node ID.
    #[cfg(feature = "search")]
    pub(crate) fn search_info(&self, out: &mut Vec<u8>, v: RespVersion) {
        let source = self.state_source();
        let state = source.lock().unwrap();
        if state.fenced {
            resp::error(out, CLUSTER_DOWN);
            return;
        }
        let mut shards = BTreeMap::<String, Vec<u16>>::new();
        for (start, end, id) in state.ranges() {
            shards.entry(id).or_default().extend([start, end]);
        }
        if shards.is_empty() {
            resp::error(out, CLUSTER_DOWN);
            return;
        }
        resp::map_header(out, 3, v);
        out.extend_from_slice(b"+num_partitions\r\n");
        resp::int(out, shards.len() as i64);
        out.extend_from_slice(b"+cluster_type\r\n+redis_oss\r\n+shards\r\n");
        array(out, shards.len());
        for (id, slots) in shards {
            let node = if id == state.own.id {
                &state.own
            } else {
                &state.nodes[&id]
            };
            resp::map_header(out, 4, v);
            out.extend_from_slice(b"+slots\r\n");
            array(out, slots.len());
            for slot in slots {
                resp::int(out, i64::from(slot));
            }
            out.extend_from_slice(b"+id\r\n+");
            out.extend_from_slice(id.as_bytes());
            out.extend_from_slice(b"\r\n+host\r\n+");
            out.extend_from_slice(node.address.ip().to_string().as_bytes());
            out.extend_from_slice(b"\r\n+port\r\n");
            resp::int(out, i64::from(node.address.port()));
        }
    }
    pub(crate) fn local_slots(&self) -> Vec<u16> {
        let source = self.state_source();
        let state = source.lock().unwrap();
        (0..SLOT_COUNT as u16)
            .filter(|slot| owns(&state.own, *slot))
            .collect()
    }
    #[cold]
    pub(crate) fn open(
        address: SocketAddr,
        broker: PubSub,
        shards: PubSub,
        primary: Arc<crate::replication::primary::Primary>,
        follower: Arc<crate::replication::follower::Follower>,
    ) -> io::Result<Option<Arc<Self>>> {
        let Some(config) = CONFIG.get() else {
            return Ok(None);
        };
        #[cfg(feature = "tls")]
        let protected = config.protected && !crate::tls::enabled();
        #[cfg(not(feature = "tls"))]
        let protected = config.protected;
        if protected {
            return Err(io::Error::other(
                "cluster-bus-port-protected-mode is enabled and TLS cluster transport is unavailable",
            ));
        }
        let bus_port = config
            .bus_port
            .or_else(|| address.port().checked_add(10000))
            .filter(|p| *p > 0)
            .ok_or_else(|| io::Error::other("cluster bus port out of range"))?;
        let mut lock_path = config.file.clone();
        lock_path.set_extension("lock");
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(lock_path)?;
        lock.try_lock().map_err(io::Error::other)?;
        let cluster = Arc::new(Self {
            links: Default::default(),
            migration: Default::default(),
            state: Mutex::new(State::restore(&config.file, address, bus_port)?),
            file: config.file.clone(),
            timeout: config.timeout,
            broker,
            shards,
            _lock: lock,
            primary,
            follower,
        });
        cluster.save(&mut cluster.state.lock().unwrap())?;
        Ok(Some(cluster))
    }
    /// Start transport only after the runtime admission registry and follower
    /// callbacks have been bound, including the initial replication role.
    pub(crate) fn start(self: &Arc<Self>) -> io::Result<()> {
        bus::start(self)
    }
    pub(crate) fn resume(&self) -> io::Result<()> {
        let target = {
            let source = self.state_source();
            let s = source.lock().unwrap();
            s.own
                .master
                .as_ref()
                .and_then(|id| s.nodes.get(id))
                .map(|n| n.address)
        };
        if let Some(target) = target {
            self.follower.configure(Some(target))?;
        }
        Ok(())
    }
    fn offset(&self) -> i64 {
        if let Some(offset) = self.scoped_offset() {
            return offset;
        }
        if self.follower.active() {
            self.follower.offset()
        } else {
            self.primary.offset()
        }
    }
    /// Rewrite current routing without treating an I/O error as a mutation.
    fn save_current(&self, state: &State) -> io::Result<()> {
        state.check_persistence()?;
        if self.defer_save() {
            return Ok(());
        }
        pending::prepare_config(&self.file, state)?.publish_config()
    }
    fn save(&self, state: &mut State) -> io::Result<()> {
        state.check_persistence()?;
        state.refresh();
        // Callers may have already changed shared routing. Even a failure before
        // rename must fence that view; private drafts returned above.
        if let Err(error) = self.save_current(state) {
            state.fenced = true;
            return Err(error);
        }
        Ok(())
    }
    /// Resolve membership and slots without acquiring keyspace locks. Only
    /// open slots need an existence lookup.
    pub(crate) fn route(
        &self,
        a: Args<'_>,
        asking: bool,
        readonly: bool,
        keys: RouteKeys<'_>,
        out: &mut Vec<u8>,
    ) -> Route {
        self.route_on(a, asking, readonly, keys, out, &self.state)
    }
    #[cfg(test)]
    pub(crate) fn route_scoped(
        &self,
        a: Args<'_>,
        asking: bool,
        readonly: bool,
        keys: RouteKeys<'_>,
        out: &mut Vec<u8>,
    ) -> Route {
        let source = self.state_source();
        self.route_on(a, asking, readonly, keys, out, &source)
    }
    fn route_on(
        &self,
        a: Args<'_>,
        asking: bool,
        readonly: bool,
        keys: RouteKeys<'_>,
        out: &mut Vec<u8>,
        control: &Mutex<State>,
    ) -> Route {
        let asking = asking || a.at(0).eq_ignore_ascii_case(b"RESTORE-ASKING");
        let Some(first) = keys.names.first() else {
            // Search has no routing keys, but even a single remaining shard
            // must not serve a stale slot map after failed publication. Carry
            // this check through EXEC for commands queued before the failure.
            #[cfg(feature = "search")]
            if keys.search && control.lock().unwrap().fenced {
                resp::error(out, CLUSTER_DOWN);
            }
            return Route::Local;
        };
        let slot = slot(first);
        if keys.names.iter().any(|key| slot != self::slot(key)) {
            resp::error(
                out,
                "-CROSSSLOT Keys in request don't hash to the same slot",
            );
            return Route::Local;
        }
        let state = control.lock().unwrap();
        let Some(owner) = state.owner(slot) else {
            resp::error(out, "-CLUSTERDOWN Hash slot not served");
            return Route::Local;
        };
        if !state.healthy(self.timeout) {
            resp::error(out, CLUSTER_DOWN);
            return Route::Local;
        }
        let importing = state.importing.contains_key(&slot);
        let migrating = (owner.id == state.own.id)
            .then(|| {
                state
                    .migrating
                    .get(&slot)
                    .and_then(|id| state.nodes.get(id))
            })
            .flatten()
            .map(|node| node.address);
        if (importing || migrating.is_some()) && a.at(0).eq_ignore_ascii_case(b"MIGRATE") {
            return Route::Local;
        }
        let local = owner.id == state.own.id
            || ((readonly || keys.sharded)
                && state.own.master.as_deref() == Some(owner.id.as_str())
                && !keys.writes)
            || (asking && importing);
        if !local {
            resp::error(out, &format!("-MOVED {slot} {}", owner.address));
            return Route::Local;
        }
        let multiple = keys.names.iter().any(|key| key != first);
        if keys.checked != 0 && (migrating.is_some() || (importing && asking && multiple)) {
            let names = keys.names[..keys.checked]
                .iter()
                .map(|key| nazo_state::DatabaseId(0).with_key(key, <[u8]>::to_vec))
                .collect();
            return Route::Migration(Migration {
                slot,
                target: migrating,
                keys: names,
            });
        }
        Route::Local
    }
    pub(crate) fn publish(&self, channel: &[u8], payload: &[u8], shard: bool) -> io::Result<()> {
        bus::publish(self, channel, payload, shard)
    }
    pub(crate) fn command(
        &self,
        db: &impl Engine,
        a: Args<'_>,
        v: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        if !a.at(0).eq_ignore_ascii_case(b"CLUSTER") {
            return Ok(false);
        }
        let sub = a.get(1).unwrap_or_default();
        if sub.eq_ignore_ascii_case(b"MIGRATION") {
            self.migration_command(a, v, out)?;
            return Ok(true);
        }
        if sub.eq_ignore_ascii_case(b"LINKS") && a.len() == 2 {
            self.links
                .reply(&self.state_source().lock().unwrap(), v, out);
            return Ok(true);
        }
        if sub.eq_ignore_ascii_case(b"SLOT-STATS") {
            self.slot_stats(db, a, v, out)?;
            return Ok(true);
        }
        if sub.eq_ignore_ascii_case(b"HELP") && a.len() == 2 {
            // Reference catalog, including entries whose execution returns
            // an explicit unsupported response at the session boundary.
            let lines = include_str!("cluster/help.txt").lines();
            array(out, lines.clone().count());
            for line in lines {
                out.push(b'+');
                out.extend_from_slice(line.as_bytes());
                out.extend_from_slice(b"\r\n");
            }
            return Ok(true);
        }
        if sub.eq_ignore_ascii_case(b"SETSLOT") && (4..=5).contains(&a.len()) {
            self.set_slot(db, a, out)?;
            return Ok(true);
        }
        if (sub.eq_ignore_ascii_case(b"COUNTKEYSINSLOT") && a.len() == 3)
            || (sub.eq_ignore_ascii_case(b"GETKEYSINSLOT") && a.len() == 4)
        {
            self.slot_keys(db, a, out)?;
            return Ok(true);
        }
        if sub.eq_ignore_ascii_case(b"RESET") && (2..=3).contains(&a.len()) {
            self.reset(db, a.get(2), out)?;
            return Ok(true);
        }
        if sub.eq_ignore_ascii_case(b"FORGET") && a.len() == 3 {
            self.forget(a.at(2), out)?;
            return Ok(true);
        }
        let current_offset = self.offset();
        if sub.eq_ignore_ascii_case(b"FLUSHSLOTS") && a.len() == 2 {
            // Use the same storage-before-topology order as SETSLOT. In
            // EXEC this view includes the writes staged by earlier commands.
            db.command_scope(|read| {
                if membership::has_keys(read)? {
                    fail(out, "DB must be empty to perform CLUSTER FLUSHSLOTS.");
                } else {
                    let source = self.state_source();
                    let mut state = source.lock().unwrap();
                    if state.own.master.is_none() {
                        state.own.slots.fill(0);
                        state.own.offset = current_offset;
                        self.save(&mut state)?;
                    }
                    out.extend_from_slice(resp::OK);
                }
                Ok((Vec::new(), ()))
            })?;
            return Ok(true);
        }
        let source = self.state_source();
        let mut s = source.lock().unwrap();
        s.own.offset = current_offset;
        if sub.eq_ignore_ascii_case(b"BUMPEPOCH") && a.len() == 2 {
            let latest = s.latest_epoch();
            if s.own.epoch != 0 && s.own.epoch == latest {
                out.extend_from_slice(b"+STILL ");
            } else {
                let Some(next) = latest.checked_add(1) else {
                    fail(out, "Cluster epoch exhausted");
                    return Ok(true);
                };
                s.epoch = next;
                s.own.epoch = next;
                self.save(&mut s)?;
                out.extend_from_slice(b"+BUMPED ");
            }
            out.extend_from_slice(s.own.epoch.to_string().as_bytes());
            out.extend_from_slice(b"\r\n");
        } else if sub.eq_ignore_ascii_case(b"MYID") && a.len() == 2 {
            resp::bulk(out, Some(s.own.id.as_bytes()));
        } else if sub.eq_ignore_ascii_case(b"COUNT-FAILURE-REPORTS") && a.len() == 3 {
            let id = String::from_utf8_lossy(a.at(2));
            if id == s.own.id || s.nodes.contains_key(id.as_ref()) {
                resp::int(
                    out,
                    s.reports.get(id.as_ref()).map_or(0, BTreeSet::len) as i64,
                );
            } else {
                fail(
                    out,
                    &format!("Unknown node {}", id.replace(['\r', '\n'], " ")),
                );
            }
        } else if sub.eq_ignore_ascii_case(b"KEYSLOT") && a.len() == 3 {
            resp::int(out, i64::from(slot(a.at(2))));
        } else if sub.eq_ignore_ascii_case(b"INFO") && a.len() == 2 {
            let assigned = s.covered();
            let masters = s.slot_primaries().count();
            let pfail = (0..SLOT_COUNT as u16)
                .filter(|slot| {
                    s.owner(*slot).is_some_and(|n| {
                        n.id != s.own.id && !n.failed && n.last.elapsed() >= self.timeout
                    })
                })
                .count();
            let failed = (0..SLOT_COUNT as u16)
                .filter(|slot| s.owner(*slot).is_some_and(|n| n.failed))
                .count();
            let ok = assigned - pfail - failed;
            let info = format!(
                "cluster_state:{}\r\ncluster_slots_assigned:{assigned}\r\ncluster_slots_ok:{ok}\r\ncluster_slots_pfail:{pfail}\r\ncluster_slots_fail:{failed}\r\ncluster_known_nodes:{}\r\ncluster_size:{masters}\r\ncluster_current_epoch:{}\r\ncluster_my_epoch:{}\r\ncluster_stats_messages_sent:{}\r\ncluster_stats_messages_received:{}\r\n",
                if s.healthy(self.timeout) {
                    "ok"
                } else {
                    "fail"
                },
                s.nodes.len() + 1,
                s.epoch,
                s.own
                    .master
                    .as_ref()
                    .and_then(|id| s.nodes.get(id))
                    .map_or(s.own.epoch, |master| master.epoch),
                s.sent,
                s.received
            );
            crate::client::text_reply(out, info.as_bytes(), v);
        } else if sub.eq_ignore_ascii_case(b"NODES") && a.len() == 2 {
            let slots = s.ranges();
            let mut text = String::new();
            for node in s.nodes() {
                s.write_node(&mut text, node, &slots, self.timeout);
                text.push('\n');
            }
            crate::client::text_reply(out, text.as_bytes(), v);
        } else if (sub.eq_ignore_ascii_case(b"REPLICAS") || sub.eq_ignore_ascii_case(b"SLAVES"))
            && a.len() == 3
        {
            let id = String::from_utf8_lossy(a.at(2));
            match s.nodes().find(|node| node.id == id) {
                None => fail(
                    out,
                    &format!("Unknown node {}", id.replace(['\r', '\n'], " ")),
                ),
                Some(primary) if primary.master.is_some() => {
                    fail(out, "The specified node is not a master")
                }
                Some(_) => {
                    let replicas = || {
                        s.nodes()
                            .filter(|node| node.master.as_deref() == Some(id.as_ref()))
                    };
                    array(out, replicas().count());
                    let mut line = String::new();
                    for replica in replicas() {
                        line.clear();
                        s.write_node(&mut line, replica, &[], self.timeout);
                        resp::bulk(out, Some(line.as_bytes()));
                    }
                }
            }
        } else if sub.eq_ignore_ascii_case(b"SLOTS") && a.len() == 2 {
            let ranges = s.ranges();
            array(out, ranges.len());
            for (start, end, id) in ranges {
                let n = if id == s.own.id {
                    &s.own
                } else {
                    &s.nodes[&id]
                };
                let nodes = std::iter::once(n)
                    .chain(
                        s.nodes()
                            .filter(|replica| replica.master.as_deref() == Some(&id)),
                    )
                    .collect::<Vec<_>>();
                array(out, 2 + nodes.len());
                resp::int(out, i64::from(start));
                resp::int(out, i64::from(end));
                for node in nodes {
                    array(out, 4);
                    resp::bulk(out, Some(node.address.ip().to_string().as_bytes()));
                    resp::int(out, i64::from(node.address.port()));
                    resp::bulk(out, Some(node.id.as_bytes()));
                    out.extend_from_slice(if v == RespVersion::Resp3 {
                        b"%0\r\n"
                    } else {
                        b"*0\r\n"
                    });
                }
            }
        } else if (sub.eq_ignore_ascii_case(b"SHARDS") || sub.eq_ignore_ascii_case(b"MYSHARDID"))
            && a.len() == 2
        {
            if sub.eq_ignore_ascii_case(b"MYSHARDID") {
                resp::bulk(out, Some(s.own.shard_id.as_bytes()));
                return Ok(true);
            }
            let primaries = s.nodes().filter(|n| n.master.is_none()).collect::<Vec<_>>();
            array(out, primaries.len());
            for master in primaries {
                let ranges = s
                    .ranges()
                    .into_iter()
                    .filter(|(_, _, id)| id == &master.id)
                    .collect::<Vec<_>>();
                resp::map_header(out, 2, v);
                resp::bulk(out, Some(b"slots"));
                array(out, ranges.len() * 2);
                for (a, b, _) in ranges {
                    resp::int(out, i64::from(a));
                    resp::int(out, i64::from(b));
                }
                resp::bulk(out, Some(b"nodes"));
                let nodes = s
                    .nodes()
                    .filter(|n| {
                        n.id == master.id || n.master.as_deref() == Some(master.id.as_str())
                    })
                    .collect::<Vec<_>>();
                array(out, nodes.len());
                for node in nodes {
                    resp::map_header(out, 7, v);
                    for (k, value) in [
                        (b"id".as_slice(), node.id.clone()),
                        (b"ip", node.address.ip().to_string()),
                        (b"endpoint", node.address.ip().to_string()),
                        (
                            b"role",
                            if node.master.is_some() {
                                "replica"
                            } else {
                                "master"
                            }
                            .to_owned(),
                        ),
                        (
                            b"health",
                            if node.id == s.own.id || node.last.elapsed() < self.timeout {
                                "online"
                            } else {
                                "fail"
                            }
                            .to_owned(),
                        ),
                    ] {
                        resp::bulk(out, Some(k));
                        resp::bulk(out, Some(value.as_bytes()));
                    }
                    resp::bulk(out, Some(b"port"));
                    resp::int(out, i64::from(node.address.port()));
                    resp::bulk(out, Some(b"replication-offset"));
                    resp::int(out, node.offset);
                }
            }
        } else if sub.eq_ignore_ascii_case(b"MEET") && (a.len() == 4 || a.len() == 5) {
            let addr = std::str::from_utf8(a.at(2))
                .ok()
                .and_then(|s| s.parse::<std::net::IpAddr>().ok())
                .zip(
                    std::str::from_utf8(a.at(3))
                        .ok()
                        .and_then(|s| s.parse::<u16>().ok()),
                );
            if let Some((ip, port)) = addr {
                let bus = if a.len() == 5 {
                    std::str::from_utf8(a.at(4))
                        .ok()
                        .and_then(|s| s.parse().ok())
                } else {
                    port.checked_add(10000)
                };
                if let Some(bus) = bus.filter(|p| *p != 0) {
                    s.seeds.insert(SocketAddr::new(ip, bus));
                    out.extend_from_slice(resp::OK);
                } else {
                    fail(out, "Invalid TCP cluster port specified");
                }
            } else {
                fail(out, "Invalid node address specified");
            }
        } else if sub.eq_ignore_ascii_case(b"SET-CONFIG-EPOCH") && a.len() == 3 {
            if s.own.epoch != 0 || !s.nodes.is_empty() {
                fail(
                    out,
                    "The user can assign a config epoch only when the node does not know any other node.",
                );
            } else if let Some(epoch) = std::str::from_utf8(a.at(2))
                .ok()
                .and_then(|s| s.parse().ok())
            {
                s.own.epoch = epoch;
                s.epoch = s.epoch.max(epoch);
                self.save(&mut s)?;
                out.extend_from_slice(resp::OK);
            } else {
                fail(out, "Invalid config epoch specified");
            }
        } else if [
            b"ADDSLOTS".as_slice(),
            b"DELSLOTS",
            b"ADDSLOTSRANGE",
            b"DELSLOTSRANGE",
        ]
        .iter()
        .any(|x| x.eq_ignore_ascii_case(sub))
        {
            let ranges = sub.to_ascii_uppercase().ends_with(b"RANGE");
            let add = sub.to_ascii_uppercase().starts_with(b"ADD");
            let nums = a
                .tail(2)
                .map(|raw| {
                    std::str::from_utf8(raw)
                        .ok()
                        .and_then(|s| s.parse::<u16>().ok())
                        .filter(|i| usize::from(*i) < SLOT_COUNT)
                })
                .collect::<Option<Vec<_>>>();
            let mut requested = BTreeSet::new();
            let valid = nums
                .as_ref()
                .is_some_and(|ns| !ns.is_empty() && (!ranges || ns.len().is_multiple_of(2)));
            if !valid {
                fail(out, "Invalid or out of range slot");
                return Ok(true);
            }
            let nums = nums.unwrap();
            if ranges {
                for p in nums.as_chunks::<2>().0 {
                    if p[0] > p[1] {
                        fail(out, "start slot number is greater than end slot number");
                        return Ok(true);
                    }
                    requested.extend(p[0]..=p[1]);
                }
            } else {
                requested.extend(nums);
            }
            for &slot in &requested {
                if add && s.owner(slot).is_some() {
                    fail(out, &format!("Slot {slot} is already busy"));
                    return Ok(true);
                }
                if !add && !owns(&s.own, slot) {
                    fail(out, &format!("Slot {slot} is already unassigned"));
                    return Ok(true);
                }
            }
            for slot in requested {
                s.unclaimed.remove(&slot);
                if add {
                    s.own.slots[slot as usize / 8] |= 1 << (slot % 8);
                } else {
                    s.own.slots[slot as usize / 8] &= !(1 << (slot % 8));
                }
            }
            self.save(&mut s)?;
            out.extend_from_slice(resp::OK);
        } else if sub.eq_ignore_ascii_case(b"REPLICATE") && a.len() == 3 {
            let id = String::from_utf8_lossy(a.at(2)).into_owned();
            let Some(master) = s.nodes.get(&id).filter(|n| n.master.is_none()).cloned() else {
                fail(out, "Unknown node or invalid master");
                return Ok(true);
            };
            if s.own.is_slot_primary() {
                fail(
                    out,
                    "To set a master the node must be empty and without assigned slots.",
                );
                return Ok(true);
            }
            if s.own.master.is_none() {
                let mut nonempty = false;
                db.visit_live_rows(&mut |k, _| {
                    nonempty |= nazo_state::DatabaseId(0).logical_key(k).is_some();
                    Ok(())
                })?;
                if nonempty {
                    fail(
                        out,
                        "To set a master the node must be empty and without assigned slots.",
                    );
                    return Ok(true);
                }
            }
            s.own.master = Some(id);
            s.own.shard_id = master.shard_id;
            s.own.slots = master.slots;
            s.own.epoch = master.epoch;
            // A pause offset belongs to the old upstream's replication stream.
            s.manual = None;
            s.election = None;
            self.save(&mut s)?;
            drop(s);
            // Shared routing is already durable. EXEC still owns a private
            // draft and handles transport failure in its publication guard.
            let mut publication = bus::RoutingPublication {
                cluster: self,
                armed: matches!(source, pending::StateSource::Shared(_)),
            };
            self.configure_follower(Some(master.address))?;
            publication.armed = false;
            out.extend_from_slice(resp::OK);
            return Ok(true);
        } else if sub.eq_ignore_ascii_case(b"FAILOVER") && (a.len() == 2 || a.len() == 3) {
            if s.own.master.is_none() {
                fail(out, "You should send CLUSTER FAILOVER to a replica");
                return Ok(true);
            }
            let takeover = a
                .get(2)
                .is_some_and(|v| v.eq_ignore_ascii_case(b"TAKEOVER"));
            let force = a.get(2).is_some_and(|v| v.eq_ignore_ascii_case(b"FORCE"));
            if a.len() == 3 && !takeover && !force {
                fail(out, "syntax error");
                return Ok(true);
            }
            if !force && !takeover {
                let master = s.nodes.get(s.own.master.as_ref().unwrap()).cloned();
                let Some(master) =
                    master.filter(|node| !node.failed && node.last.elapsed() < self.timeout)
                else {
                    fail(
                        out,
                        "Master is down or failed, please use CLUSTER FAILOVER FORCE",
                    );
                    return Ok(true);
                };
                s.manual = Some(Manual {
                    deadline: Instant::now() + Duration::from_secs(5),
                    master_offset: None,
                });
                s.election = None;
                drop(s);
                bus::manual_start(self, SocketAddr::new(master.address.ip(), master.bus));
                out.extend_from_slice(resp::OK);
                return Ok(true);
            }
            // FORCE and TAKEOVER supersede any pending coordinated failover,
            // including its expiration deadline.
            s.manual = None;
            s.epoch += 1;
            let epoch = s.epoch;
            s.election = Some((epoch, BTreeSet::new(), Instant::now()));
            if takeover {
                drop(s);
                self.promote(failover::Promotion::Takeover(epoch))?;
            } else {
                self.save(&mut s)?;
                drop(s);
                bus::broadcast(self, 5, &[], true)?;
            }
            out.extend_from_slice(resp::OK);
            return Ok(true);
        } else if sub.eq_ignore_ascii_case(b"SAVECONFIG") && a.len() == 2 {
            self.save_current(&s)?;
            out.extend_from_slice(resp::OK);
        } else {
            resp::unknown_command(out, a);
        }
        Ok(true)
    }

    fn slot_keys(&self, db: &impl Engine, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
        let get = a.len() == 4;
        let numbers = DecimalI64::decode(a.at(2)).and_then(|slot| {
            let limit = if get { DecimalI64::decode(a.at(3))? } else { 0 };
            Ok((slot, limit))
        });
        let Ok((target, limit)) = numbers else {
            fail(out, "value is not an integer or out of range");
            return Ok(());
        };
        if !(0..SLOT_COUNT as i64).contains(&target) || limit < 0 {
            fail(
                out,
                if get {
                    "Invalid slot or number of keys"
                } else {
                    "Invalid slot"
                },
            );
            return Ok(());
        }
        let target = target as u16;
        let limit = usize::try_from(limit).unwrap_or(usize::MAX);
        if get && limit == 0 {
            array(out, 0);
            return Ok(());
        }
        db.command_scope(|read| {
            let mut keys = Vec::new();
            let mut count = 0;
            read.any_stored_key(&mut |physical| {
                if let Some(key) = nazo_state::DatabaseId(0).logical_key(physical)
                    && slot(key) == target
                {
                    if get {
                        keys.push(key.to_vec());
                        return keys.len() == limit;
                    }
                    count += 1;
                }
                false
            })?;
            if get {
                array(out, keys.len());
                for key in keys {
                    resp::bulk(out, Some(&key));
                }
            } else {
                resp::int(out, count);
            }
            Ok((Vec::new(), ()))
        })
    }

    fn set_slot(&self, db: &impl Engine, a: Args<'_>, out: &mut Vec<u8>) -> io::Result<()> {
        let target = DecimalI64::decode(a.at(2))
            .ok()
            .and_then(|value| u16::try_from(value).ok())
            .filter(|value| usize::from(*value) < SLOT_COUNT);
        let Some(target) = target else {
            fail(out, "Invalid or out of range slot");
            return Ok(());
        };
        let offset = self.offset();
        // Admission also quiesces already routed commands. Keep storage before
        // cluster control, as EXEC and TRIMSLOTS do, until ownership is saved.
        db.command_scope(|read| {
            let source = self.state_source();
            let mut state = source.lock().unwrap();
            state.own.offset = offset;
            let kind = a.at(3);
            let node = a.get(4).map(|id| String::from_utf8_lossy(id).into_owned());
            if kind.eq_ignore_ascii_case(b"STABLE") && a.len() == 4 {
                state.importing.remove(&target);
                state.migrating.remove(&target);
            } else if let Some(id) = node {
                if id != state.own.id && !state.nodes.contains_key(&id) {
                    fail(out, "Unknown node");
                    return Ok((Vec::new(), ()));
                }
                if kind.eq_ignore_ascii_case(b"MIGRATING") {
                    if !owns(&state.own, target) {
                        fail(out, "I'm not the owner of hash slot");
                        return Ok((Vec::new(), ()));
                    }
                    state.migrating.insert(target, id);
                } else if kind.eq_ignore_ascii_case(b"IMPORTING") {
                    if owns(&state.own, target) {
                        fail(out, &format!("I'm already the owner of hash slot {target}"));
                        return Ok((Vec::new(), ()));
                    }
                    state.importing.insert(target, id);
                } else if kind.eq_ignore_ascii_case(b"NODE") {
                    let transferring = id != state.own.id && owns(&state.own, target);
                    let occupied = (transferring || state.migrating.contains_key(&target))
                        && read.any_stored_key(&mut |physical| {
                            nazo_state::DatabaseId(0)
                                .logical_key(physical)
                                .is_some_and(|key| slot(key) == target)
                        })?;
                    if transferring && occupied {
                        fail(out, &format!("Can't assign hashslot {target} to a different node while I still hold keys for this hash slot."));
                        return Ok((Vec::new(), ()));
                    }
                    if !occupied {
                        state.migrating.remove(&target);
                    }
                    state.assign_slot(target, Arc::from(id.as_str()));
                } else {
                    fail(out, "Invalid CLUSTER SETSLOT action or number of arguments. Try CLUSTER HELP");
                    return Ok((Vec::new(), ()));
                }
            } else {
                fail(out, "Invalid CLUSTER SETSLOT action or number of arguments. Try CLUSTER HELP");
                return Ok((Vec::new(), ()));
            }
            self.save(&mut state)?;
            out.extend_from_slice(resp::OK);
            Ok((Vec::new(), ()))
        })
    }
}
