use super::{
    Address, Failover, Instance, Master, Sentinel, State, elapsed,
    wire::{Link, Value},
};
use std::{
    collections::BTreeMap,
    io,
    sync::Arc,
    thread,
    time::{Duration, Instant, SystemTime},
};

#[cfg(test)]
#[path = "incarnation_tests.rs"]
mod incarnation_tests;
#[cfg(test)]
#[path = "peer_identity_tests.rs"]
mod peer_identity_tests;
#[cfg(test)]
#[path = "timeout_tests.rs"]
mod timeout_tests;
#[cfg(test)]
#[path = "transition_tests.rs"]
mod transition_tests;

struct Peer {
    command: Option<Link>,
    subscription: Option<Link>,
    auth: (String, String),
    ping: Option<Instant>,
    info: Option<Instant>,
    publish: Option<Instant>,
    subscribed: Option<Instant>,
    activity: Option<Instant>,
}
impl Peer {
    fn new(user: &str, password: &str) -> Self {
        Self {
            command: None,
            subscription: None,
            auth: (user.into(), password.into()),
            ping: None,
            info: None,
            publish: None,
            subscribed: None,
            activity: None,
        }
    }
    fn connect(
        &mut self,
        address: &Address,
        user: &str,
        password: &str,
        timeout: Duration,
        owner: &super::lifecycle::Owner,
    ) -> io::Result<&mut Link> {
        if self.auth.0 != user || self.auth.1 != password {
            *self = Self::new(user, password);
        }
        if self.command.is_none() {
            self.command = Some(Link::connect(address, user, password, timeout, owner)?);
        }
        Ok(self.command.as_mut().unwrap())
    }
}
#[derive(Default)]
struct Group {
    incarnation: u64,
    peers: BTreeMap<Address, Peer>,
    asked: Option<Instant>,
}

impl Group {
    fn node_peer(&mut self, owner: &Master, node: &Instance) -> &mut Peer {
        self.peers
            .entry(node.address.clone())
            .or_insert_with(|| Peer::new(&owner.auth_user, &owner.auth_pass))
    }
}

#[derive(Default)]
struct Worker {
    groups: BTreeMap<String, Group>,
}

impl Worker {
    fn group(&mut self, name: &str, owner: &Master) -> &mut Group {
        let group = self.groups.entry(name.into()).or_default();
        if group.incarnation != owner.incarnation {
            *group = Group {
                incarnation: owner.incarnation,
                ..Group::default()
            };
        }
        group
    }

    fn round(&mut self, this: &Sentinel, state: &State) {
        for (name, m) in &state.masters {
            if this.lifecycle.stopped() {
                return;
            }
            if !this.owns_monitor(name, m) {
                continue;
            }
            // Probe timers and authenticated transports belong to one
            // monitored name, even when another name uses this address.
            let group = self.group(name, m);
            let mut keep = std::collections::BTreeSet::new();
            for node in std::iter::once(&m.node).chain(m.replicas.values()) {
                if this.lifecycle.stopped() {
                    return;
                }
                keep.insert(node.address.clone());
                let peer = group.node_peer(m, node);
                poll_node(this, state, name, m, node, peer);
            }
            let peers = &mut group.peers;
            if this.lifecycle.stopped() {
                return;
            }
            let ask_period = state.debug["ASK-PERIOD"].min(m.down_after.max(100));
            if due(group.asked, ask_period) {
                group.asked = Some(Instant::now());
                check_quorum(this, name, m, peers, &mut keep);
            } else {
                keep.extend(m.sentinels.values().map(|n| n.address.clone()));
            }
            advance_owned(this, name, m, peers);
            peers.retain(|address, _| keep.contains(address));
        }
        // Dropping a removed monitor closes every transport it owned.
        let live = this.state.lock().unwrap();
        self.groups.retain(|name, group| {
            live.masters
                .get(name)
                .is_some_and(|master| master.incarnation == group.incarnation)
        });
    }
}

pub(super) fn start(this: &Arc<Sentinel>) -> io::Result<()> {
    let weak = Arc::downgrade(this);
    this.lifecycle.spawn(move || {
        let mut worker = Worker::default();
        let mut previous = SystemTime::now();
        loop {
            let Some(this) = weak.upgrade() else {
                return;
            };
            if this.lifecycle.stopped() {
                return;
            }
            let state = {
                let mut s = this.state.lock().unwrap();
                let wall = SystemTime::now();
                if wall.duration_since(previous).is_err()
                    || wall
                        .duration_since(previous)
                        .is_ok_and(|d| d > Duration::from_millis(s.debug["TILT-TRIGGER"]))
                {
                    s.tilt_until =
                        Some(Instant::now() + Duration::from_millis(s.debug["TILT-PERIOD"]));
                }
                previous = wall;
                if s.tilt_until.is_some_and(|at| Instant::now() >= at) {
                    s.tilt_until = None;
                }
                if this.unsynced.load(std::sync::atomic::Ordering::Acquire) {
                    let _ = this.save(&s);
                }
                s.clone()
            };
            worker.round(&this, &state);
            if this.lifecycle.stopped() {
                return;
            }
            this.scripts.tick(
                state.debug["SCRIPT-MAX-RUNTIME"],
                state.debug["SCRIPT-RETRY-DELAY"],
            );
            drop(this);
            thread::park_timeout(Duration::from_millis(50));
        }
    })
}
fn due(at: Option<Instant>, period: u64) -> bool {
    at.is_none_or(|at| elapsed(at) >= period)
}
fn timeout(m: &Master) -> Duration {
    Duration::from_millis((m.down_after / 5).clamp(20, 200))
}
struct NodeObservation {
    answer: Option<String>,
    health: Option<bool>,
}

fn poll_node(this: &Sentinel, s: &State, name: &str, m: &Master, node: &Instance, peer: &mut Peer) {
    let observed = observe_node(this, s, name, m, node, peer);
    apply_node_observation(this, s, name, m, node, observed);
}

fn observe_node(
    this: &Sentinel,
    s: &State,
    name: &str,
    m: &Master,
    node: &Instance,
    peer: &mut Peer,
) -> NodeObservation {
    let ping_period = s.debug["PING-PERIOD"].min(m.down_after.max(50));
    let need_ping = due(peer.ping, ping_period);
    let info_period = if m.failover.is_some() || m.node.down_since.is_some() {
        s.debug["INFO-PERIOD"].min(500)
    } else {
        s.debug["INFO-PERIOD"]
    };
    let need_info = due(peer.info, info_period);
    let mut answer = None;
    let mut health = None;
    if need_ping || need_info {
        let result = (|| {
            let link = peer.connect(
                &node.address,
                &m.auth_user,
                &m.auth_pass,
                timeout(m),
                &this.lifecycle,
            )?;
            if need_ping {
                let reply = link.data_command(m, &[b"PING"], &this.lifecycle)?;
                match reply {
                    Value::Text(ref raw) if raw == b"PONG" => {}
                    Value::Error(ref raw)
                        if raw.starts_with(b"LOADING") || raw.starts_with(b"MASTERDOWN") => {}
                    _ => return Err(io::Error::other("unavailable monitored instance")),
                }
            }
            if need_info {
                let reply = link.data_command(m, &[b"INFO"], &this.lifecycle)?;
                if let Some(raw) = reply.text() {
                    answer = Some(String::from_utf8_lossy(raw).into_owned());
                }
            }
            Ok(())
        })();
        if need_ping {
            peer.ping = Some(Instant::now());
        }
        if need_info {
            peer.info = Some(Instant::now());
        }
        health = Some(result.is_ok());
        if result.is_err() {
            peer.command = None;
        }
    }
    if peer.subscription.is_none() {
        peer.subscription = Link::connect(
            &node.address,
            &m.auth_user,
            &m.auth_pass,
            timeout(m),
            &this.lifecycle,
        )
        .and_then(|link| link.subscribe(&this.lifecycle))
        .ok();
        if peer.subscription.is_some() {
            peer.subscribed = Some(Instant::now());
            peer.activity = peer.subscribed;
        }
    }
    if let Some(sub) = peer.subscription.as_mut() {
        match sub.messages(&this.lifecycle) {
            Ok(messages) => {
                if !messages.is_empty() {
                    peer.activity = Some(Instant::now());
                }
                for msg in messages {
                    this.hello_from_monitor(s, name, &msg)
                }
            }
            Err(_) => peer.subscription = None,
        }
    }
    if peer
        .subscribed
        .is_some_and(|at| elapsed(at) > s.debug["MIN-LINK-RECONNECT-PERIOD"])
        && peer
            .activity
            .is_some_and(|at| elapsed(at) > s.debug["PUBLISH-PERIOD"].saturating_mul(3))
    {
        peer.subscription = None;
    }
    if due(peer.publish, s.debug["PUBLISH-PERIOD"]) {
        let hello = this.hello_message_for_monitor(name, Some(m));
        if let Some(hello) = hello {
            let result = peer
                .connect(
                    &node.address,
                    &m.auth_user,
                    &m.auth_pass,
                    timeout(m),
                    &this.lifecycle,
                )
                .and_then(|link| {
                    link.data_command(
                        m,
                        &[b"PUBLISH", b"__sentinel__:hello", hello.as_bytes()],
                        &this.lifecycle,
                    )
                });
            if result.is_err() {
                peer.command = None;
            }
            peer.publish = Some(Instant::now());
        }
    }
    NodeObservation { answer, health }
}

fn apply_node_observation(
    this: &Sentinel,
    s: &State,
    name: &str,
    owner: &Master,
    node: &Instance,
    observed: NodeObservation,
) {
    let NodeObservation { answer, health } = observed;
    let mut state = this.state.lock().unwrap();
    let Some(current) = state.masters.get_mut(name) else {
        return;
    };
    if current.incarnation != owner.incarnation {
        return;
    }
    let is_master = current.node.address == node.address;
    let n = if is_master {
        &mut current.node
    } else if let Some(n) = current
        .replicas
        .values_mut()
        .find(|n| n.address == node.address)
    {
        n
    } else {
        return;
    };
    if let Some(ok) = health {
        if ok {
            n.last_ok = Some(Instant::now());
            n.disconnected = false;
            n.last_ping = None;
        } else {
            n.disconnected = true;
            n.last_ping.get_or_insert_with(Instant::now);
        }
    }
    let was_down = n.down_since.is_some();
    let mut discovered = Vec::new();
    if let Some(info) = answer {
        let fields = parse_info(&info);
        n.runid = fields
            .get("run_id")
            .map_or_else(|| n.runid.clone(), |v| v.to_string());
        let role = fields.get("role").unwrap_or(&"master").to_string();
        if n.role != role {
            n.role_at = Instant::now();
        }
        n.role = role;
        n.priority = fields
            .get("slave_priority")
            .and_then(|v| v.parse().ok())
            .unwrap_or(100);
        n.offset = fields
            .get("slave_repl_offset")
            .or_else(|| fields.get("master_repl_offset"))
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        n.link_up = fields.get("master_link_status") == Some(&"up");
        n.link_down_ms = fields
            .get("master_link_down_since_seconds")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(0)
            .saturating_mul(1000);
        n.announced = fields.get("replica_announced") != Some(&"0");
        if let Some(host) = fields.get("master_host")
            && let Some(port) = fields.get("master_port").and_then(|v| v.parse().ok())
            && let Ok(next_master) = Address::new(host.to_string(), port)
        {
            if n.master.as_ref() != Some(&next_master) {
                n.config_at = Instant::now();
            }
            n.master = Some(next_master);
        }
        if is_master {
            for (key, value) in &fields {
                if key
                    .strip_prefix("slave")
                    .is_some_and(|tail| tail.bytes().all(|b| b.is_ascii_digit()))
                {
                    let parts = value
                        .split(',')
                        .filter_map(|part| part.split_once('='))
                        .collect::<BTreeMap<_, _>>();
                    if let Some(host) = parts.get("ip")
                        && let Some(port) = parts.get("port").and_then(|v| v.parse().ok())
                        && let Ok(address) = Address::new(host.to_string(), port)
                    {
                        discovered.push(address);
                    }
                }
            }
        }
        n.info_at = Some(Instant::now());
        n.info = Some(info);
    }
    if elapsed(n.last_ok.unwrap_or(n.created)) > current.down_after
        || (is_master
            && n.role == "slave"
            && elapsed(n.role_at)
                > current
                    .down_after
                    .saturating_add(s.debug["INFO-PERIOD"].saturating_mul(2)))
    {
        n.down_since.get_or_insert_with(Instant::now);
    } else {
        n.down_since = None;
    }
    let now_down = n.down_since.is_some();
    let mut changed = false;
    for addr in discovered {
        if addr != current.node.address && !current.replicas.values().any(|n| n.address == addr) {
            current.replicas.insert(addr.label(), Instance::new(addr));
            changed = true;
        }
    }
    if is_master && was_down != now_down {
        this.event(
            if now_down { "+sdown" } else { "-sdown" },
            name,
            current,
            "",
        );
    }
    if changed {
        let _ = this.save(&state);
    }
}
fn parse_info(text: &str) -> BTreeMap<&str, &str> {
    text.lines()
        .filter_map(|line| line.trim_end_matches('\r').split_once(':'))
        .collect()
}
impl Sentinel {
    fn owns_monitor(&self, name: &str, owner: &Master) -> bool {
        self.state
            .lock()
            .unwrap()
            .masters
            .get(name)
            .is_some_and(|current| current.incarnation == owner.incarnation)
    }
    #[cfg(test)]
    fn hello_message(&self, name: &str) -> Option<String> {
        self.hello_message_for_monitor(name, None)
    }
    fn hello_message_for_monitor(&self, name: &str, owner: Option<&Master>) -> Option<String> {
        if self.unsynced.load(std::sync::atomic::Ordering::Acquire) {
            return None;
        }
        let s = self.state.lock().unwrap();
        let m = s.masters.get(name)?;
        if owner.is_some_and(|owner| owner.incarnation != m.incarnation) {
            return None;
        }
        let ip = if s.config["announce-ip"].is_empty() {
            self.address.ip().to_string()
        } else {
            s.config["announce-ip"].clone()
        };
        let port = s.config["announce-port"]
            .parse::<u16>()
            .ok()
            .filter(|p| *p != 0)
            .unwrap_or(self.address.port());
        let target = m
            .failover
            .as_ref()
            .filter(|f| f.promoted)
            .map_or(&m.node.address, |f| &f.target);
        Some(format!(
            "{ip},{port},{},{},{name},{},{},{}",
            s.id,
            s.epoch,
            target.announced(&s),
            target.port,
            m.config_epoch
        ))
    }
    fn hello_from_monitor(&self, observed: &State, owner: &str, raw: &[u8]) {
        self.receive_hello(raw, Some((observed, owner)));
    }
    pub(super) fn hello(&self, raw: &[u8]) {
        self.receive_hello(raw, None);
    }
    fn receive_hello(&self, raw: &[u8], source: Option<(&State, &str)>) {
        let Ok(raw) = std::str::from_utf8(raw) else {
            return;
        };
        let p = raw.split(',').collect::<Vec<_>>();
        if p.len() != 8 || p[2].len() != 40 || !p[2].bytes().all(|b| b.is_ascii_hexdigit()) {
            return;
        }
        let (Ok(port), Ok(epoch), Ok(master_port), Ok(config_epoch)) = (
            p[1].parse::<u16>(),
            p[3].parse::<u64>(),
            p[6].parse::<u16>(),
            p[7].parse::<u64>(),
        ) else {
            return;
        };
        if port == 0 || master_port == 0 {
            return;
        }
        if self.state.lock().unwrap().config["resolve-hostnames"] != "yes"
            && (p[0].parse::<std::net::IpAddr>().is_err()
                || p[5].parse::<std::net::IpAddr>().is_err())
        {
            return;
        }
        let (Ok(address), Ok(target)) = (
            Address::new(p[0].into(), port),
            Address::new(p[5].into(), master_port),
        ) else {
            return;
        };
        let mut s = self.state.lock().unwrap();
        if let Some((observed, owner)) = source {
            // A subscription can carry another monitored name's HELLO. Retain
            // that routing, but bind both source and destination to this round.
            for name in [owner, p[4]] {
                let Some(previous) = observed.masters.get(name) else {
                    return;
                };
                if s.masters
                    .get(name)
                    .is_none_or(|current| current.incarnation != previous.incarnation)
                {
                    return;
                }
            }
        }
        if p[2] == s.id {
            return;
        }
        if s.config["resolve-hostnames"] != "yes"
            && (p[0].parse::<std::net::IpAddr>().is_err()
                || p[5].parse::<std::net::IpAddr>().is_err())
        {
            return;
        }
        if !s.masters.contains_key(p[4]) {
            return;
        }
        let mut changed = epoch > s.epoch;
        s.epoch = s.epoch.max(epoch);
        let m = s.masters.get_mut(p[4]).unwrap();
        m.sentinels
            .retain(|id, n| id == p[2] || n.address != address);
        if !m.sentinels.contains_key(p[2]) {
            changed = true;
        }
        let peer = m
            .sentinels
            .entry(p[2].into())
            .or_insert_with(|| Instance::new(address.clone()));
        peer.address = address;
        peer.runid = p[2].into();
        peer.hello_at = Some(Instant::now());
        if config_epoch > m.config_epoch {
            m.config_epoch = config_epoch;
            changed = true;
            if m.node.address != target {
                let old = std::mem::replace(&mut m.node, Instance::new(target.clone()));
                let old_address = old.address.clone();
                m.replicas.retain(|_, n| n.address != target);
                m.replicas.insert(old.address.label(), old);
                m.objective_down = None;
                m.failover = None;
                m.promoted_address = None;
                this_event_switch(self, p[4], m, &old_address, false);
            }
        }
        if changed {
            let _ = self.save(&s);
        }
    }
}
fn this_event_switch(this: &Sentinel, name: &str, m: &Master, old: &Address, leader: bool) {
    let target = &m.node.address;
    let message = format!(
        "{name} {} {} {} {}",
        old.host, old.port, target.host, target.port
    );
    this.channels.publish(b"+switch-master", message.as_bytes());
    if !m.notification_script.is_empty() {
        this.scripts.push(vec![
            m.notification_script.clone(),
            "+switch-master".into(),
            message,
        ]);
    }
    if !m.reconfig_script.is_empty() {
        this.scripts.push(vec![
            m.reconfig_script.clone(),
            name.into(),
            if leader {
                "leader".into()
            } else {
                "observer".into()
            },
            "start".into(),
            old.host.clone(),
            old.port.to_string(),
            target.host.clone(),
            target.port.to_string(),
        ]);
    }
}
fn check_quorum(
    this: &Sentinel,
    name: &str,
    owner: &Master,
    peers: &mut BTreeMap<Address, Peer>,
    keep: &mut std::collections::BTreeSet<Address>,
) {
    let (s, m) = {
        let state = this.state.lock().unwrap();
        let Some(m) = state.masters.get(name) else {
            return;
        };
        if m.incarnation != owner.incarnation {
            return;
        }
        (state.clone(), m.clone())
    };
    let observed = observe_quorum(&this.lifecycle, &s, &m, peers, keep);
    apply_quorum_observation(this, name, &m, observed);
}

struct QuorumObservation {
    down: usize,
    votes: usize,
    replies: Vec<(String, bool, String, u64)>,
}

fn observe_quorum(
    lifecycle: &super::lifecycle::Owner,
    s: &State,
    m: &Master,
    peers: &mut BTreeMap<Address, Peer>,
    keep: &mut std::collections::BTreeSet<Address>,
) -> QuorumObservation {
    let mut down = usize::from(m.node.down_since.is_some());
    let mut votes = usize::from(
        m.voted_for == s.id && m.vote_epoch == m.failover.as_ref().map_or(0, |f| f.epoch),
    );
    let epoch = m.failover.as_ref().map_or(s.epoch, |f| f.epoch).to_string();
    let ask_id = if m.failover.is_some() {
        s.id.as_bytes()
    } else {
        b"*"
    };
    let port = m.node.address.port.to_string();
    let mut replies = Vec::new();
    for (id, node) in &m.sentinels {
        keep.insert(node.address.clone());
        let peer = peers
            .entry(node.address.clone())
            .or_insert_with(|| Peer::new(&s.config["sentinel-user"], &s.config["sentinel-pass"]));
        let result = peer
            .connect(
                &node.address,
                &s.config["sentinel-user"],
                &s.config["sentinel-pass"],
                timeout(m),
                lifecycle,
            )
            .and_then(|link| {
                link.command(
                    &[
                        b"SENTINEL",
                        b"IS-MASTER-DOWN-BY-ADDR",
                        m.node.address.host.as_bytes(),
                        port.as_bytes(),
                        epoch.as_bytes(),
                        ask_id,
                    ],
                    lifecycle,
                )
            });
        let mut good = false;
        let mut voted_for = String::new();
        let mut vote_epoch = 0;
        if let Ok(Value::Array(v)) = result
            && v.len() == 3
        {
            good = true;
            down += usize::from(v[0].integer() == Some(1));
            voted_for = String::from_utf8_lossy(v[1].text().unwrap_or(b"*")).into_owned();
            vote_epoch = v[2].integer().unwrap_or(0) as u64;
            if voted_for == s.id && Some(vote_epoch) == m.failover.as_ref().map(|f| f.epoch) {
                votes += 1;
            }
        }
        if !good {
            peer.command = None;
        }
        replies.push((id.clone(), good, voted_for, vote_epoch));
    }
    QuorumObservation {
        down,
        votes,
        replies,
    }
}

fn apply_quorum_observation(this: &Sentinel, name: &str, m: &Master, observed: QuorumObservation) {
    let QuorumObservation {
        down,
        votes,
        replies,
    } = observed;
    let mut state = this.state.lock().unwrap();
    if state.tilt_until.is_some() || this.unsynced.load(std::sync::atomic::Ordering::Acquire) {
        return;
    }
    let Some(current) = state.masters.get_mut(name) else {
        return;
    };
    if current.incarnation != m.incarnation || current.node.address != m.node.address {
        return;
    }
    for (id, good, leader, epoch) in replies {
        if let Some(n) = current.sentinels.get_mut(&id) {
            n.disconnected = !good;
            if good {
                n.last_ok = Some(Instant::now());
                n.down_since = None;
                n.leader = leader;
                n.leader_epoch = epoch;
            } else if elapsed(n.last_ok.unwrap_or(n.created)) > current.down_after {
                n.down_since.get_or_insert_with(Instant::now);
            }
        }
    }
    if current.node.down_since.is_some() && down >= current.quorum {
        if current.objective_down.is_none() {
            current.objective_down = Some(Instant::now());
            this.event("+odown", name, current, "");
        }
    } else if current.objective_down.take().is_some() {
        this.event("-odown", name, current, "");
    }
    let total = current.sentinels.len() + 1;
    if let Some(f) = current.failover.as_mut() {
        if (f.forced || (votes >= current.quorum && votes > total / 2)) && f.phase == "wait_start" {
            f.phase = "send_slaveof_noone";
            this.event("+elected-leader", name, current, "");
            if state.simulation & 1 != 0 {
                std::process::exit(99);
            }
        }
        return;
    }
    // Stagger initiators by one complete peer request round. A peer which
    // cannot gather votes does not permanently prevent the next rank trying.
    let rank = state.masters[name]
        .sentinels
        .iter()
        .filter(|(id, node)| *id < &state.id && node.available(m.down_after))
        .count() as u64;
    let round = state.debug["ASK-PERIOD"].min(m.down_after.max(100)).max(50);
    let jitter = rank
        .saturating_mul(round.saturating_mul(2))
        .saturating_add(u64::from_str_radix(&state.id[..4], 16).unwrap_or(0) % round);
    let current = state.masters.get(name).unwrap();
    if current.objective_down.is_none_or(|t| elapsed(t) < jitter)
        || current
            .last_attempt
            .is_some_and(|at| elapsed(at) < current.failover_timeout.saturating_mul(2))
    {
        return;
    }
    let Some(target) = current.candidate().map(|n| n.address.clone()) else {
        return;
    };
    state.epoch = state.epoch.saturating_add(1);
    let epoch = state.epoch;
    let id = state.id.clone();
    let current = state.masters.get_mut(name).unwrap();
    current.vote_epoch = epoch;
    current.voted_for = id;
    current.last_attempt = Some(Instant::now());
    current.failover = Some(Failover {
        epoch,
        target,
        started: Instant::now(),
        forced: false,
        promoted: false,
        phase: "wait_start",
    });
    if this.save(&state).is_err() {
        state.masters.get_mut(name).unwrap().failover = None;
    }
}
fn command(
    owner: &super::lifecycle::Owner,
    peers: &mut BTreeMap<Address, Peer>,
    m: &Master,
    address: &Address,
    args: &[&[u8]],
) -> io::Result<Value> {
    let peer = peers
        .entry(address.clone())
        .or_insert_with(|| Peer::new(&m.auth_user, &m.auth_pass));
    let result = peer
        .connect(address, &m.auth_user, &m.auth_pass, timeout(m), owner)
        .and_then(|link| link.data_command(m, args, owner));
    if result.is_err() {
        peer.command = None;
    }
    result
}
fn follow(
    owner: &super::lifecycle::Owner,
    peers: &mut BTreeMap<Address, Peer>,
    m: &Master,
    address: &Address,
    target: Option<&Address>,
) -> io::Result<()> {
    let port = target.map_or_else(|| "ONE".into(), |n| n.port.to_string());
    let host = target.map_or("NO", |n| n.host.as_str());
    if !matches!(command(owner,peers,m,address,&[b"MULTI"] )?,Value::Text(v) if v==b"OK") {
        return Err(io::Error::other(
            "Sentinel reconfiguration transaction rejected",
        ));
    }
    for args in [
        vec![b"SLAVEOF".as_slice(), host.as_bytes(), port.as_bytes()],
        vec![b"CONFIG".as_slice(), b"REWRITE"],
        vec![b"CLIENT".as_slice(), b"KILL", b"TYPE", b"normal"],
        vec![b"CLIENT".as_slice(), b"KILL", b"TYPE", b"pubsub"],
    ] {
        if !matches!(command(owner,peers,m,address,&args)?,Value::Text(v)if v==b"QUEUED") {
            let _ = command(owner, peers, m, address, &[b"DISCARD"]);
            return Err(io::Error::other("Sentinel reconfiguration queue rejected"));
        }
    }
    if !matches!(
        command(owner, peers, m, address, &[b"EXEC"])?,
        Value::Array(_)
    ) {
        return Err(io::Error::other("Sentinel reconfiguration failed"));
    }
    Ok(())
}

fn same_failover(current: &Master, observed: &Failover) -> bool {
    current.failover.as_ref().is_some_and(|next| {
        next.epoch == observed.epoch
            && next.target == observed.target
            && next.started == observed.started
            && next.forced == observed.forced
            && next.promoted == observed.promoted
            && next.phase == observed.phase
    })
}

fn abort_observed_failover(current: &mut Master, observed: &Failover) -> bool {
    if observed.promoted || !same_failover(current, observed) {
        return false;
    }
    current.failover = None;
    true
}

fn complete_observed_failover(current: &mut Master, observed: &Failover) -> Option<Address> {
    if !observed.promoted
        || !same_failover(current, observed)
        || current.config_epoch != observed.epoch
        || current.promoted_address.as_ref() != Some(&observed.target)
    {
        return None;
    }
    let promoted = current
        .replicas
        .iter()
        .find(|(_, n)| n.address == observed.target)
        .map(|(key, _)| key.clone())
        .and_then(|key| current.replicas.remove(&key))
        .unwrap_or_else(|| Instance::new(observed.target.clone()));
    let old = std::mem::replace(&mut current.node, promoted);
    let old_address = old.address.clone();
    current.replicas.insert(old.address.label(), old);
    current.node.down_since = None;
    current.objective_down = None;
    current.failover = None;
    current.promoted_address = None;
    Some(old_address)
}

fn finish_failover(this: &Sentinel, name: &str, owner: &Master, observed: &Failover) {
    let mut state = this.state.lock().unwrap();
    let Some(current) = state.masters.get_mut(name) else {
        return;
    };
    if current.incarnation != owner.incarnation {
        return;
    }
    let Some(old_address) = complete_observed_failover(current, observed) else {
        return;
    };
    this_event_switch(this, name, current, &old_address, true);
    // The old durable representation already contains promoted_address. A
    // failed rewrite must retain the same committed target in memory; recovery
    // chooses it from either the old marker or the completed node record.
    let _ = this.save(&state);
}

#[cfg(test)]
fn advance(this: &Sentinel, name: &str, peers: &mut BTreeMap<Address, Peer>) {
    let owner = this.state.lock().unwrap().masters.get(name).cloned();
    if let Some(owner) = owner {
        advance_owned(this, name, &owner, peers);
    }
}

fn advance_owned(this: &Sentinel, name: &str, owner: &Master, peers: &mut BTreeMap<Address, Peer>) {
    let (s, m) = {
        let state = this.state.lock().unwrap();
        let Some(m) = state.masters.get(name) else {
            return;
        };
        if m.incarnation != owner.incarnation {
            return;
        }
        (state.clone(), m.clone())
    };
    if s.tilt_until.is_some() || this.unsynced.load(std::sync::atomic::Ordering::Acquire) {
        return;
    }
    let Some(f) = m.failover.clone() else {
        // A recovered old primary must follow the durable elected master.
        // An observer must not undo a promotion before its configuration epoch
        // arrives on the hello channel.
        if !m.node.available(m.down_after) || m.node.role != "master" {
            return;
        }
        for n in m.replicas.values() {
            if n.available(m.down_after)
                && n.info_at.is_some()
                && ((n.role == "master"
                    && elapsed(n.role_at) > s.debug["PUBLISH-PERIOD"].saturating_mul(4))
                    || (n.role == "slave"
                        && n.master.as_ref().is_some_and(|a| a != &m.node.address)
                        && elapsed(n.config_at) > m.failover_timeout))
            {
                let _ = follow(
                    &this.lifecycle,
                    peers,
                    &m,
                    &n.address,
                    Some(&m.node.address),
                );
            }
        }
        return;
    };
    let phase_timeout = if f.phase == "wait_start" {
        s.debug["ELECTION-TIMEOUT"].min(m.failover_timeout)
    } else {
        m.failover_timeout
    };
    if elapsed(f.started) > phase_timeout {
        // Promotion is already durable. The deadline bounds reconfiguration,
        // and cannot turn that committed decision back into an aborted vote.
        if f.promoted {
            finish_failover(this, name, &m, &f);
            return;
        }
        let mut state = this.state.lock().unwrap();
        if let Some(current) = state.masters.get_mut(name)
            && current.incarnation == m.incarnation
            && abort_observed_failover(current, &f)
        {
            this.event(
                if f.phase == "wait_start" {
                    "-failover-abort-not-elected"
                } else {
                    "-failover-abort-timeout"
                },
                name,
                current,
                "",
            );
        }
        return;
    }
    if f.phase == "wait_start" {
        return;
    }
    if !f.promoted {
        if f.phase == "send_slaveof_noone" {
            if follow(&this.lifecycle, peers, &m, &f.target, None).is_ok() {
                let mut state = this.state.lock().unwrap();
                if let Some(current) = state.masters.get_mut(name)
                    && current.incarnation == m.incarnation
                    && let Some(next) = current.failover.as_mut()
                    && next.epoch == f.epoch
                {
                    next.phase = "wait_promotion";
                }
            }
            return;
        }
        let promoted = m
            .replicas
            .values()
            .any(|n| n.address == f.target && n.role == "master");
        if promoted {
            let mut state = this.state.lock().unwrap();
            let Some(current) = state.masters.get_mut(name) else {
                return;
            };
            if current.incarnation != m.incarnation {
                return;
            }
            let Some(next) = current.failover.as_mut() else {
                return;
            };
            if next.epoch != f.epoch {
                return;
            }
            next.promoted = true;
            next.phase = "reconf_slaves";
            current.config_epoch = f.epoch;
            current.promoted_address = Some(f.target.clone());
            if this.save(&state).is_err() {
                if let Some(next) = state
                    .masters
                    .get_mut(name)
                    .and_then(|m| m.failover.as_mut())
                {
                    next.promoted = false;
                    next.phase = "wait_promotion";
                }
                state.masters.get_mut(name).unwrap().promoted_address = None;
                return;
            }
            if state.simulation & 2 != 0 {
                std::process::exit(99);
            }
        }
        return;
    }
    let mut pending = 0;
    let mut sent = 0;
    for n in m
        .replicas
        .values()
        .chain(std::iter::once(&m.node))
        .filter(|n| n.address != f.target)
    {
        if !n.available(m.down_after) {
            continue;
        }
        if n.master.as_ref() == Some(&f.target) && n.link_up {
            continue;
        }
        pending += 1;
        if sent < m.parallel_syncs {
            let _ = follow(&this.lifecycle, peers, &m, &n.address, Some(&f.target));
            sent += 1;
        }
    }
    if pending == 0 || elapsed(f.started) > s.debug["SLAVE-RECONF-TIMEOUT"] {
        finish_failover(this, name, &m, &f);
    }
}
