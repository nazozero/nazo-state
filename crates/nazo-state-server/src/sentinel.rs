//! Sentinel wire protocol and durable election state. Monitoring never holds
//! the command-state lock across network I/O, and a vote is durable before it
//! is returned to another Sentinel.
mod lifecycle;
mod monitor;
mod scripts;
mod wire;

use crate::{
    resp::{self, Args},
    resp_codec::RespVersion,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::{self, Write},
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub(crate) struct Options {
    pub file: PathBuf,
    pub deny_scripts: bool,
}
pub(crate) static CONFIG: OnceLock<Options> = OnceLock::new();
pub(crate) fn enabled() -> bool {
    CONFIG.get().is_some()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Address {
    host: String,
    port: u16,
    #[serde(default)]
    hostname: Option<String>,
}
impl PartialEq for Address {
    fn eq(&self, other: &Self) -> bool {
        self.host == other.host && self.port == other.port
    }
}
impl Eq for Address {}
impl PartialOrd for Address {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Address {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (&self.host, self.port).cmp(&(&other.host, other.port))
    }
}
impl Address {
    fn new(host: String, port: u16) -> io::Result<Self> {
        let (ip, hostname) = if let Ok(ip) = host.parse::<IpAddr>() {
            (ip, None)
        } else {
            let ip = (host.as_str(), port)
                .to_socket_addrs()?
                .next()
                .ok_or_else(|| {
                    io::Error::new(
                        io::ErrorKind::AddrNotAvailable,
                        "unresolved Sentinel endpoint",
                    )
                })?
                .ip();
            (ip, Some(host))
        };
        Ok(Self {
            host: ip.to_string(),
            port,
            hostname,
        })
    }
    fn announced<'a>(&'a self, state: &State) -> &'a str {
        if state.config["announce-hostnames"] == "yes" {
            self.hostname.as_deref().unwrap_or(&self.host)
        } else {
            &self.host
        }
    }
    fn socket(&self) -> io::Result<SocketAddr> {
        (self.host.as_str(), self.port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::AddrNotAvailable,
                    "unresolved Sentinel endpoint",
                )
            })
    }
    fn label(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Instance {
    address: Address,
    #[serde(default)]
    runid: String,
    #[serde(skip, default = "Instant::now")]
    created: Instant,
    #[serde(skip)]
    last_ok: Option<Instant>,
    #[serde(skip)]
    last_ping: Option<Instant>,
    #[serde(skip)]
    disconnected: bool,
    #[serde(skip)]
    down_since: Option<Instant>,
    #[serde(skip)]
    info: Option<String>,
    #[serde(skip)]
    info_at: Option<Instant>,
    #[serde(skip)]
    role: String,
    #[serde(skip, default = "Instant::now")]
    role_at: Instant,
    #[serde(skip, default = "Instant::now")]
    config_at: Instant,
    #[serde(skip)]
    master: Option<Address>,
    #[serde(skip)]
    link_up: bool,
    #[serde(skip)]
    link_down_ms: u64,
    #[serde(skip)]
    offset: i64,
    #[serde(skip, default = "priority")]
    priority: u64,
    #[serde(skip, default = "yes")]
    announced: bool,
    #[serde(skip)]
    leader: String,
    #[serde(skip)]
    leader_epoch: u64,
    #[serde(skip)]
    hello_at: Option<Instant>,
}
fn priority() -> u64 {
    100
}
fn yes() -> bool {
    true
}
impl Instance {
    fn new(address: Address) -> Self {
        Self {
            address,
            runid: String::new(),
            created: Instant::now(),
            last_ok: None,
            last_ping: None,
            disconnected: true,
            down_since: None,
            info: None,
            info_at: None,
            role: String::new(),
            role_at: Instant::now(),
            config_at: Instant::now(),
            master: None,
            link_up: false,
            link_down_ms: 0,
            offset: 0,
            priority: 100,
            announced: true,
            leader: String::new(),
            leader_epoch: 0,
            hello_at: None,
        }
    }
    fn available(&self, down_after: u64) -> bool {
        self.last_ok
            .is_some_and(|t| t.elapsed() < Duration::from_millis(down_after))
            && self.down_since.is_none()
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Master {
    #[serde(skip)]
    incarnation: u64,
    node: Instance,
    quorum: usize,
    down_after: u64,
    failover_timeout: u64,
    parallel_syncs: usize,
    #[serde(default)]
    config_epoch: u64,
    #[serde(default)]
    promoted_address: Option<Address>,
    #[serde(default)]
    vote_epoch: u64,
    #[serde(default)]
    voted_for: String,
    #[serde(default)]
    auth_user: String,
    #[serde(default)]
    auth_pass: String,
    #[serde(default)]
    renamed: BTreeMap<String, String>,
    #[serde(default)]
    notification_script: String,
    #[serde(default)]
    reconfig_script: String,
    #[serde(default)]
    replicas: BTreeMap<String, Instance>,
    #[serde(default)]
    sentinels: BTreeMap<String, Instance>,
    #[serde(skip)]
    objective_down: Option<Instant>,
    #[serde(skip)]
    failover: Option<Failover>,
    #[serde(skip)]
    last_attempt: Option<Instant>,
}
#[derive(Clone)]
struct Failover {
    epoch: u64,
    target: Address,
    started: Instant,
    forced: bool,
    promoted: bool,
    phase: &'static str,
}
impl Master {
    fn candidate(&self) -> Option<&Instance> {
        self.replicas
            .values()
            .filter(|r| {
                r.priority != 0
                    && r.available(self.down_after)
                    && r.role == "slave"
                    && r.announced
                    && r.info_at.is_some_and(|t| {
                        t.elapsed()
                            < Duration::from_millis(self.down_after.saturating_mul(5).max(5000))
                    })
                    && r.link_down_ms
                        <= self
                            .down_after
                            .saturating_mul(10)
                            .saturating_add(self.node.down_since.map_or(0, elapsed))
            })
            .min_by(|a, b| {
                a.priority
                    .cmp(&b.priority)
                    .then(b.offset.cmp(&a.offset))
                    .then(a.runid.cmp(&b.runid))
            })
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct State {
    #[serde(skip)]
    incarnation_counter: u64,
    id: String,
    epoch: u64,
    masters: BTreeMap<String, Master>,
    config: BTreeMap<String, String>,
    debug: BTreeMap<String, u64>,
    #[serde(skip)]
    tilt_until: Option<Instant>,
    #[serde(skip)]
    simulation: u8,
}
impl State {
    fn next_incarnation(&mut self) -> io::Result<u64> {
        self.incarnation_counter = self
            .incarnation_counter
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Sentinel monitor identity exhausted"))?;
        Ok(self.incarnation_counter)
    }

    fn initialize_incarnations(&mut self) -> io::Result<()> {
        for master in self.masters.values_mut() {
            self.incarnation_counter = self
                .incarnation_counter
                .checked_add(1)
                .ok_or_else(|| io::Error::other("Sentinel monitor identity exhausted"))?;
            master.incarnation = self.incarnation_counter;
        }
        Ok(())
    }
}

impl Default for State {
    fn default() -> Self {
        Self {
            incarnation_counter: 0,
            id: crate::identity::new(),
            epoch: 0,
            masters: BTreeMap::new(),
            config: [
                ("resolve-hostnames", "no"),
                ("announce-hostnames", "no"),
                ("tls-verify-hostnames", "yes"),
                ("announce-ip", ""),
                ("announce-port", "0"),
                ("sentinel-user", ""),
                ("sentinel-pass", ""),
                ("loglevel", "notice"),
            ]
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .collect(),
            debug: [
                ("INFO-PERIOD", 10000),
                ("PING-PERIOD", 1000),
                ("ASK-PERIOD", 1000),
                ("PUBLISH-PERIOD", 2000),
                ("DEFAULT-DOWN-AFTER", 30000),
                ("DEFAULT-FAILOVER-TIMEOUT", 180000),
                ("TILT-TRIGGER", 2000),
                ("TILT-PERIOD", 30000),
                ("SLAVE-RECONF-TIMEOUT", 10000),
                ("MIN-LINK-RECONNECT-PERIOD", 15000),
                ("ELECTION-TIMEOUT", 10000),
                ("SCRIPT-MAX-RUNTIME", 60000),
                ("SCRIPT-RETRY-DELAY", 30000),
            ]
            .into_iter()
            .map(|(k, v)| (k.into(), v))
            .collect(),
            tilt_until: None,
            simulation: 0,
        }
    }
}
pub(crate) struct Sentinel {
    state: Mutex<State>,
    address: SocketAddr,
    channels: nazo_state::pubsub::PubSub,
    scripts: scripts::Queue,
    lifecycle: lifecycle::Owner,
    unsynced: AtomicBool,
    _file_lock: File,
}
impl Drop for Sentinel {
    fn drop(&mut self) {
        // The last Arc can be released by the monitor itself. Explicit outer
        // owner join is separate; Drop only wakes it and Queue reaps children.
        self.lifecycle.request_stop();
    }
}
fn elapsed(at: Instant) -> u64 {
    at.elapsed().as_millis().min(u128::from(u64::MAX)) as u64
}
fn text(raw: &[u8]) -> String {
    String::from_utf8_lossy(raw).into_owned()
}
fn positive(raw: &[u8]) -> Option<u64> {
    std::str::from_utf8(raw)
        .ok()?
        .parse::<i64>()
        .ok()
        .filter(|n| *n > 0)
        .map(|n| n as u64)
}
fn integer(raw: &[u8]) -> Option<i64> {
    std::str::from_utf8(raw).ok()?.parse().ok()
}
fn map(out: &mut Vec<u8>, version: RespVersion, rows: &[(String, String)]) {
    let r3 = version == RespVersion::Resp3;
    out.extend_from_slice(resp::numeric_line(
        &mut [0; 24],
        if r3 { b'%' } else { b'*' },
        (rows.len() * if r3 { 1 } else { 2 }) as i64,
    ));
    for (k, v) in rows {
        resp::bulk(out, Some(k.as_bytes()));
        resp::bulk(out, Some(v.as_bytes()));
    }
}
fn array(out: &mut Vec<u8>, n: usize) {
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', n as i64));
}
fn arity(out: &mut Vec<u8>, sub: &[u8]) {
    resp::wrong_arity(out, format!("sentinel|{}", text(sub)).as_bytes());
}

impl Sentinel {
    pub(crate) fn open(
        address: SocketAddr,
        channels: nazo_state::pubsub::PubSub,
    ) -> io::Result<Option<Arc<Self>>> {
        let Some(options) = CONFIG.get() else {
            return Ok(None);
        };
        let file_lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(options.file.with_extension("lock"))?;
        file_lock.try_lock().map_err(io::Error::other)?;
        let mut state = match fs::read(&options.file) {
            Ok(bytes) => serde_json::from_slice::<State>(&bytes).map_err(io::Error::other)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => State::default(),
            Err(e) => return Err(e),
        };
        state.initialize_incarnations()?;
        for m in state.masters.values_mut() {
            if let Some(target) = m.promoted_address.take() {
                let promoted = m
                    .replicas
                    .iter()
                    .find(|(_, n)| n.address == target)
                    .map(|(key, _)| key.clone())
                    .and_then(|key| m.replicas.remove(&key))
                    .unwrap_or_else(|| Instance::new(target));
                let old = std::mem::replace(&mut m.node, promoted);
                m.replicas.insert(old.address.label(), old);
            }
            m.node.disconnected = true;
            for n in m.replicas.values_mut().chain(m.sentinels.values_mut()) {
                n.disconnected = true;
            }
        }
        let this = Arc::new(Self {
            state: Mutex::new(state),
            address,
            channels,
            scripts: scripts::Queue::default(),
            lifecycle: lifecycle::Owner::default(),
            unsynced: AtomicBool::new(false),
            _file_lock: file_lock,
        });
        this.save(&this.state.lock().unwrap())?;
        monitor::start(&this)?;
        Ok(Some(this))
    }
    /// Permanently stop monitor work and script admission. This does not wait
    /// for a round already in progress or for a process to exit.
    pub(crate) fn request_stop(&self) {
        // Publish monitor cancellation only after script admission is closed.
        // A round observing cancellation cannot launch a queued child afterward.
        self.scripts.request_stop();
        self.lifecycle.request_stop();
    }

    /// Wait for the actual monitor and all owned script children. Call without
    /// activity/control/active/history/apply/storage or Sentinel state locks held.
    #[allow(dead_code, reason = "cold entry point for the outer terminal owner")]
    pub(crate) fn join(&self) -> io::Result<()> {
        self.request_stop();
        self.lifecycle.join(&self.scripts)
    }
    fn save(&self, state: &State) -> io::Result<()> {
        let result = self.write_state(state);
        self.unsynced.store(result.is_err(), Ordering::Release);
        result
    }
    fn write_state(&self, state: &State) -> io::Result<()> {
        let path = &CONFIG.get().expect("Sentinel mode").file;
        let temp = path.with_extension("tmp");
        let mut file = File::create(&temp)?;
        serde_json::to_writer(&mut file, state).map_err(io::Error::other)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        #[cfg(unix)]
        File::open(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new(".")),
        )?
        .sync_all()?;
        Ok(())
    }
    fn save_reply(&self, state: &State, out: &mut Vec<u8>) {
        match self.save(state) {
            Ok(()) => out.extend_from_slice(resp::OK),
            Err(e) => resp::error(
                out,
                &format!("-ERR Failed to save Sentinel configuration: {e}"),
            ),
        }
    }
    fn event(&self, event: &str, name: &str, m: &Master, suffix: &str) {
        let message = format!(
            "master {name} {} {}{suffix}",
            m.node.address.host, m.node.address.port
        );
        self.channels.publish(event.as_bytes(), message.as_bytes());
        if !m.notification_script.is_empty() {
            self.scripts
                .push(vec![m.notification_script.clone(), event.into(), message]);
        }
    }
    pub(crate) fn info(&self) -> String {
        let s = self.state.lock().unwrap();
        let (running, queued) = self.scripts.counts();
        let mut info = format!(
            "# Sentinel\r\nsentinel_masters:{}\r\nsentinel_tilt:{}\r\nsentinel_tilt_since_seconds:{}\r\nsentinel_running_scripts:{running}\r\nsentinel_scripts_queue_length:{queued}\r\nsentinel_simulate_failure_flags:{}\r\n",
            s.masters.len(),
            u8::from(s.tilt_until.is_some()),
            if s.tilt_until.is_some() { 0 } else { -1 },
            s.simulation
        );
        for (i, (name, m)) in s.masters.iter().enumerate() {
            info.push_str(&format!(
                "master{i}:name={name},status={},address={},slaves={},sentinels={}\r\n",
                if m.objective_down.is_some() {
                    "odown"
                } else if m.node.down_since.is_some() {
                    "sdown"
                } else {
                    "ok"
                },
                m.node.address.label(),
                m.replicas.len(),
                m.sentinels.len() + 1
            ));
        }
        info
    }
    #[allow(clippy::too_many_arguments)]
    fn instance(
        &self,
        s: &State,
        name: &str,
        n: &Instance,
        kind: &str,
        m: &Master,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) {
        let mut flags = Vec::new();
        if n.down_since.is_some() {
            flags.push("s_down");
        }
        if kind == "master" && m.objective_down.is_some() {
            flags.push("o_down");
        }
        flags.push(kind);
        if n.disconnected {
            flags.push("disconnected");
        }
        if kind == "master" && m.failover.is_some() {
            flags.push("failover_in_progress");
        }
        let mut rows = vec![
            ("name".into(), name.into()),
            ("ip".into(), n.address.announced(s).into()),
            ("port".into(), n.address.port.to_string()),
            ("runid".into(), n.runid.clone()),
            ("flags".into(), flags.join(",")),
            ("link-pending-commands".into(), "0".into()),
            ("link-refcount".into(), "1".into()),
            (
                "last-ping-sent".into(),
                n.last_ping.map_or(0, elapsed).to_string(),
            ),
            (
                "last-ok-ping-reply".into(),
                elapsed(n.last_ok.unwrap_or(n.created)).to_string(),
            ),
            (
                "last-ping-reply".into(),
                elapsed(n.last_ok.unwrap_or(n.created)).to_string(),
            ),
            ("down-after-milliseconds".into(), m.down_after.to_string()),
        ];
        if let Some(at) = n.down_since {
            rows.push(("s-down-time".into(), elapsed(at).to_string()));
        }
        if kind == "master" {
            if let Some(at) = m.objective_down {
                rows.push(("o-down-time".into(), elapsed(at).to_string()));
            }
            if let Some(f) = &m.failover {
                rows.push(("failover-state".into(), f.phase.into()));
            }
        }
        if kind != "sentinel" {
            rows.extend([
                (
                    "info-refresh".into(),
                    n.info_at.map_or(0, elapsed).to_string(),
                ),
                (
                    "role-reported".into(),
                    if n.role.is_empty() {
                        kind.into()
                    } else {
                        n.role.clone()
                    },
                ),
                ("role-reported-time".into(), elapsed(n.role_at).to_string()),
            ]);
        }
        if kind == "master" {
            rows.extend([
                ("config-epoch".into(), m.config_epoch.to_string()),
                ("num-slaves".into(), m.replicas.len().to_string()),
                ("num-other-sentinels".into(), m.sentinels.len().to_string()),
                ("quorum".into(), m.quorum.to_string()),
                ("failover-timeout".into(), m.failover_timeout.to_string()),
                ("parallel-syncs".into(), m.parallel_syncs.to_string()),
            ]);
            if !m.notification_script.is_empty() {
                rows.push(("notification-script".into(), m.notification_script.clone()));
            }
            if !m.reconfig_script.is_empty() {
                rows.push(("client-reconfig-script".into(), m.reconfig_script.clone()));
            }
        } else if kind == "slave" {
            rows.extend([
                ("master-link-down-time".into(), n.link_down_ms.to_string()),
                (
                    "master-link-status".into(),
                    if n.link_up { "ok".into() } else { "err".into() },
                ),
                (
                    "master-host".into(),
                    n.master
                        .as_ref()
                        .map_or_else(|| "?".into(), |a| a.announced(s).into()),
                ),
                (
                    "master-port".into(),
                    n.master.as_ref().map_or(0, |a| a.port).to_string(),
                ),
                ("slave-priority".into(), n.priority.to_string()),
                ("slave-repl-offset".into(), n.offset.to_string()),
                (
                    "replica-announced".into(),
                    u8::from(n.announced).to_string(),
                ),
            ]);
        } else {
            rows.extend([
                (
                    "last-hello-message".into(),
                    n.hello_at.map_or(0, elapsed).to_string(),
                ),
                (
                    "voted-leader".into(),
                    if n.leader.is_empty() {
                        "?".into()
                    } else {
                        n.leader.clone()
                    },
                ),
                ("voted-leader-epoch".into(), n.leader_epoch.to_string()),
            ]);
        }
        let _ = s;
        map(out, version, &rows);
    }
    pub(crate) fn command(&self, a: Args<'_>, version: RespVersion, out: &mut Vec<u8>) -> bool {
        if a.at(0).eq_ignore_ascii_case(b"ROLE") {
            if a.len() != 1 {
                resp::wrong_arity(out, b"role");
                return true;
            }
            let s = self.state.lock().unwrap();
            array(out, 2);
            resp::bulk(out, Some(b"sentinel"));
            array(out, s.masters.len());
            for name in s.masters.keys() {
                resp::bulk(out, Some(name.as_bytes()));
            }
            return true;
        }
        if a.at(0).eq_ignore_ascii_case(b"PUBLISH") {
            if a.len() != 3 {
                resp::wrong_arity(out, b"publish");
            } else if a.at(1) != b"__sentinel__:hello" {
                resp::error(
                    out,
                    "-ERR Only HELLO messages are accepted by Sentinel instances.",
                );
            } else {
                self.hello(a.at(2));
                resp::int(out, 1);
            }
            return true;
        }
        if !a.at(0).eq_ignore_ascii_case(b"SENTINEL") {
            return false;
        }
        let Some(sub) = a.get(1) else {
            resp::wrong_arity(out, b"sentinel");
            return true;
        };
        let sub = sub.to_ascii_lowercase();
        if let Some((_, row)) = crate::commands::acl_metadata(a) {
            let arity = row[1].as_i64().unwrap();
            if (arity > 0 && a.len() != arity as usize)
                || (arity < 0 && a.len() < arity.unsigned_abs() as usize)
            {
                arity_error(out, &sub);
                return true;
            }
        }
        let mut s = self.state.lock().unwrap();
        match sub.as_slice() {
            b"help" if a.len() == 2 => {
                let lines: Vec<String> = serde_json::from_str(include_str!("sentinel/help.json"))
                    .expect("Sentinel help");
                array(out, lines.len());
                for line in lines {
                    out.push(b'+');
                    resp::error(out, &line);
                }
            }
            b"myid" if a.len() == 2 => {
                resp::bulk(out, Some(s.id.as_bytes()));
            }
            b"masters" if a.len() == 2 => {
                array(out, s.masters.len());
                for (n, m) in &s.masters {
                    self.instance(&s, n, &m.node, "master", m, version, out);
                }
            }
            b"master" | b"replicas" | b"slaves" | b"sentinels" if a.len() == 3 => {
                if let Some(m) = s.masters.get(&text(a.at(2))) {
                    if sub == b"master" {
                        self.instance(&s, &text(a.at(2)), &m.node, "master", m, version, out);
                    } else if sub == b"sentinels" {
                        array(out, m.sentinels.len());
                        for (n, i) in &m.sentinels {
                            self.instance(&s, n, i, "sentinel", m, version, out);
                        }
                    } else {
                        let nodes = m.replicas.iter().filter(|(_, n)| n.announced);
                        array(out, nodes.clone().count());
                        for (n, i) in nodes {
                            self.instance(&s, n, i, "slave", m, version, out);
                        }
                    }
                } else {
                    resp::error(out, "-ERR No such master with that name");
                }
            }
            b"get-master-addr-by-name" if a.len() == 3 => {
                if let Some(m) = s.masters.get(&text(a.at(2))) {
                    let addr = m
                        .failover
                        .as_ref()
                        .filter(|f| f.promoted)
                        .map_or(&m.node.address, |f| &f.target);
                    array(out, 2);
                    resp::bulk(out, Some(addr.announced(&s).as_bytes()));
                    resp::bulk(out, Some(addr.port.to_string().as_bytes()));
                } else {
                    out.extend_from_slice(if version == RespVersion::Resp3 {
                        b"_\r\n"
                    } else {
                        b"*-1\r\n"
                    });
                }
            }
            b"monitor" if a.len() == 6 => {
                let (name, host) = (text(a.at(2)), text(a.at(3)));
                let Some(quorum) = integer(a.at(5)) else {
                    resp::error(out, "-ERR Invalid quorum");
                    return true;
                };
                let Some(port) = integer(a.at(4)) else {
                    resp::error(out, "-ERR Invalid port");
                    return true;
                };
                if quorum <= 0 {
                    resp::error(out, "-ERR Quorum must be 1 or greater.");
                } else if name.bytes().any(|b| b.is_ascii_control()) {
                    resp::error(out, "-ERR Master name must not contain control characters");
                } else if (host.parse::<IpAddr>().is_err()
                    && s.config["resolve-hostnames"] != "yes")
                    || (host.as_str(), 1).to_socket_addrs().is_err()
                {
                    resp::error(out, "-ERR Invalid IP address or hostname specified");
                } else if !(1..=65535).contains(&port) {
                    resp::error(out, "-ERR Invalid port number");
                } else if s.masters.contains_key(&name) {
                    resp::error(out, "-ERR Duplicate master name.");
                } else {
                    let Ok(address) = Address::new(host, port as u16) else {
                        resp::error(out, "-ERR Invalid IP address or hostname specified");
                        return true;
                    };
                    let incarnation = match s.next_incarnation() {
                        Ok(incarnation) => incarnation,
                        Err(error) => {
                            resp::error(out, &format!("-ERR {error}"));
                            return true;
                        }
                    };
                    let m = Master {
                        incarnation,
                        node: Instance::new(address),
                        quorum: quorum as usize,
                        down_after: s.debug["DEFAULT-DOWN-AFTER"],
                        failover_timeout: s.debug["DEFAULT-FAILOVER-TIMEOUT"],
                        parallel_syncs: 1,
                        config_epoch: 0,
                        promoted_address: None,
                        vote_epoch: 0,
                        voted_for: String::new(),
                        auth_user: String::new(),
                        auth_pass: String::new(),
                        renamed: BTreeMap::new(),
                        notification_script: String::new(),
                        reconfig_script: String::new(),
                        replicas: BTreeMap::new(),
                        sentinels: BTreeMap::new(),
                        objective_down: None,
                        failover: None,
                        last_attempt: None,
                    };
                    self.event("+monitor", &name, &m, &format!(" quorum {quorum}"));
                    s.masters.insert(name, m);
                    self.save_reply(&s, out);
                }
            }
            b"remove" if a.len() == 3 => {
                if let Some(m) = s.masters.remove(&text(a.at(2))) {
                    self.event("-monitor", &text(a.at(2)), &m, "");
                    self.save_reply(&s, out);
                } else {
                    resp::error(out, "-ERR No such master with that name");
                }
            }
            b"reset" if a.len() == 3 => {
                let mut count = 0;
                for (n, m) in &mut s.masters {
                    if crate::commands::scan::config_pattern_matches(a.at(2), n.as_bytes()) {
                        m.node = Instance::new(m.node.address.clone());
                        m.replicas.clear();
                        m.sentinels.clear();
                        m.failover = None;
                        m.objective_down = None;
                        m.last_attempt = None;
                        count += 1;
                    }
                }
                if let Err(e) = self.save(&s) {
                    resp::error(out, &format!("-ERR {e}"));
                } else {
                    resp::int(out, count);
                }
            }
            b"flushconfig" if a.len() == 2 => self.save_reply(&s, out),
            b"ckquorum" if a.len() == 3 => {
                if let Some(m) = s.masters.get(&text(a.at(2))) {
                    let usable = 1 + m
                        .sentinels
                        .values()
                        .filter(|n| n.available(m.down_after))
                        .count();
                    let no_quorum = usable < m.quorum;
                    let no_auth = usable < m.sentinels.len().div_ceil(2) + 1;
                    if !no_quorum && !no_auth {
                        resp::error(
                            out,
                            &format!(
                                "+OK {usable} usable Sentinels. Quorum and failover authorization can be reached"
                            ),
                        );
                    } else {
                        let mut why = Vec::new();
                        if no_quorum {
                            why.push("Not enough available Sentinels to reach the specified quorum for this master");
                        }
                        if no_auth {
                            why.push("Not enough available Sentinels to reach the majority and authorize a failover");
                        }
                        resp::error(
                            out,
                            &format!("-NOQUORUM {usable} usable Sentinels. {}", why.join(". ")),
                        );
                    }
                } else {
                    resp::error(out, "-ERR No such master with that name");
                }
            }
            b"is-master-down-by-addr" if a.len() == 6 => {
                let Some(port) = integer(a.at(3)) else {
                    resp::error(out, "-ERR value is not an integer or out of range");
                    return true;
                };
                let Some(epoch) = integer(a.at(4)) else {
                    resp::error(out, "-ERR value is not an integer or out of range");
                    return true;
                };
                let tilted = s.tilt_until.is_some();
                let mut vote = "*".to_owned();
                let mut vote_epoch = 0;
                let mut down = false;
                let name = s
                    .masters
                    .iter()
                    .find(|(_, m)| {
                        m.node.address.host == text(a.at(2))
                            && i64::from(m.node.address.port) == port
                    })
                    .map(|(n, _)| n.clone());
                if let Some(name) = name {
                    let own_id = s.id.clone();
                    let previous_epoch = s.epoch;
                    let next_epoch = (epoch as u64).max(s.epoch);
                    if a.at(5) != b"*" {
                        s.epoch = next_epoch;
                    }
                    let m = s.masters.get_mut(&name).unwrap();
                    let previous_vote = m.vote_epoch;
                    down = !tilted && m.node.down_since.is_some();
                    if a.at(5) != b"*" {
                        if epoch as u64 > m.vote_epoch && epoch as u64 >= next_epoch {
                            m.vote_epoch = epoch as u64;
                            m.voted_for = text(a.at(5));
                            if m.voted_for != own_id {
                                m.last_attempt = Some(Instant::now());
                            }
                        }
                        vote = m.voted_for.clone();
                        vote_epoch = m.vote_epoch;
                    }
                    let changed =
                        previous_epoch != s.epoch || previous_vote != s.masters[&name].vote_epoch;
                    if (changed || self.unsynced.load(Ordering::Acquire))
                        && let Err(e) = self.save(&s)
                    {
                        resp::error(out, &format!("-ERR Failed to persist Sentinel vote: {e}"));
                        return true;
                    }
                }
                array(out, 3);
                resp::int(out, i64::from(down));
                resp::bulk(out, Some(vote.as_bytes()));
                resp::int(out, vote_epoch as i64);
            }
            b"failover" if a.len() == 3 => {
                let name = text(a.at(2));
                if let Some(m) = s.masters.get(&name) {
                    if m.failover.is_some() {
                        resp::error(out, "-INPROG Failover already in progress");
                    } else if let Some(target) = m.candidate().map(|n| n.address.clone()) {
                        s.epoch = s.epoch.saturating_add(1);
                        let epoch = s.epoch;
                        let id = s.id.clone();
                        let m = s.masters.get_mut(&name).unwrap();
                        m.vote_epoch = epoch;
                        m.voted_for = id;
                        m.failover = Some(Failover {
                            epoch,
                            target,
                            started: Instant::now(),
                            forced: true,
                            promoted: false,
                            phase: "wait_start",
                        });
                        m.last_attempt = Some(Instant::now());
                        match self.save(&s) {
                            Ok(()) => out.extend_from_slice(resp::OK),
                            Err(error) => {
                                s.masters.get_mut(&name).unwrap().failover = None;
                                resp::error(
                                    out,
                                    &format!("-ERR Failed to persist Sentinel election: {error}"),
                                );
                            }
                        }
                    } else {
                        resp::error(out, "-NOGOODSLAVE No suitable replica to promote");
                    }
                } else {
                    resp::error(out, "-ERR No such master with that name");
                }
            }
            b"pending-scripts" if a.len() == 2 => self.scripts.reply(version, out),
            b"info-cache" => {
                let items = s
                    .masters
                    .iter()
                    .filter(|(n, _)| a.len() == 2 || a.tail(2).any(|v| v == n.as_bytes()));
                array(out, items.clone().count() * 2);
                for (n, m) in items {
                    resp::bulk(out, Some(n.as_bytes()));
                    array(out, m.replicas.len() + 1);
                    for i in std::iter::once(&m.node).chain(m.replicas.values()) {
                        array(out, 2);
                        resp::int(out, i.info_at.map_or(0, elapsed) as i64);
                        resp::bulk(out, i.info.as_ref().map(|v| v.as_bytes()));
                    }
                }
            }
            b"set" if a.len() >= 3 => self.set(&mut s, a, out),
            b"config" if a.len() >= 4 => self.config(&mut s, a, version, out),
            b"debug" => {
                if a.len() == 2 {
                    let rows = s
                        .debug
                        .iter()
                        .map(|(k, v)| (k.clone(), v.to_string()))
                        .collect::<Vec<_>>();
                    map(out, version, &rows);
                } else {
                    let mut i = 2;
                    while i < a.len() {
                        let key = text(a.at(i)).to_ascii_uppercase();
                        if i + 1 >= a.len() || !s.debug.contains_key(&key) {
                            resp::error(
                                out,
                                &format!(
                                    "-ERR Unknown option or number of arguments for SENTINEL DEBUG '{}'",
                                    text(a.at(i))
                                ),
                            );
                            return true;
                        }
                        let Some(v) = positive(a.at(i + 1)) else {
                            resp::error(
                                out,
                                &format!(
                                    "-ERR Invalid argument '{}' for SENTINEL DEBUG '{}'",
                                    text(a.at(i + 1)),
                                    text(a.at(i))
                                ),
                            );
                            return true;
                        };
                        s.debug.insert(key, v);
                        i += 2;
                    }
                    out.extend_from_slice(resp::OK);
                }
            }
            b"simulate-failure" => {
                s.simulation = 0;
                for v in a.tail(2) {
                    if v.eq_ignore_ascii_case(b"crash-after-election") {
                        s.simulation |= 1;
                    } else if v.eq_ignore_ascii_case(b"crash-after-promotion") {
                        s.simulation |= 2;
                    } else if v.eq_ignore_ascii_case(b"help") {
                        array(out, 2);
                        resp::bulk(out, Some(b"crash-after-election"));
                        resp::bulk(out, Some(b"crash-after-promotion"));
                        return true;
                    } else {
                        resp::error(out, "-ERR Unknown failure simulation specified");
                        return true;
                    }
                }
                out.extend_from_slice(resp::OK);
            }
            _ => {
                resp::error(
                    out,
                    &format!(
                        "-ERR unknown subcommand '{}'. Try SENTINEL HELP.",
                        text(a.at(1))
                    ),
                );
            }
        }
        true
    }
    fn set(&self, s: &mut State, a: Args<'_>, out: &mut Vec<u8>) {
        let Some(m) = s.masters.get_mut(&text(a.at(2))) else {
            resp::error(out, "-ERR No such master with that name");
            return;
        };
        let mut i = 3;
        while i < a.len() {
            let key = text(a.at(i)).to_ascii_lowercase();
            let Some(raw) = a.get(i + 1) else {
                resp::error(
                    out,
                    &format!(
                        "-ERR Unknown option or number of arguments for SENTINEL SET '{}'",
                        text(a.at(i))
                    ),
                );
                return;
            };
            match key.as_str() {
                "down-after-milliseconds" | "failover-timeout" | "parallel-syncs" | "quorum" => {
                    let Some(v) = positive(raw) else {
                        resp::error(
                            out,
                            &format!(
                                "-ERR Invalid argument '{}' for SENTINEL SET '{}'",
                                text(raw),
                                key
                            ),
                        );
                        return;
                    };
                    match key.as_str() {
                        "down-after-milliseconds" => m.down_after = v,
                        "failover-timeout" => m.failover_timeout = v,
                        "parallel-syncs" => m.parallel_syncs = v as usize,
                        _ => m.quorum = v as usize,
                    }
                }
                "auth-pass" => m.auth_pass = text(raw),
                "auth-user" => m.auth_user = text(raw),
                "rename-command" => {
                    let Some(new) = a.get(i + 2) else {
                        resp::error(out, "-ERR syntax error");
                        return;
                    };
                    if raw.is_empty() || new.is_empty() {
                        resp::error(
                            out,
                            &format!("-ERR Invalid argument '' for SENTINEL SET '{key}'"),
                        );
                        return;
                    }
                    m.renamed.insert(text(raw).to_ascii_uppercase(), text(new));
                    i += 1;
                }
                "notification-script" | "client-reconfig-script" => {
                    if CONFIG.get().is_none_or(|o| o.deny_scripts) {
                        resp::error(
                            out,
                            "-ERR Reconfiguration of scripts path is denied for security reasons. Check the deny-scripts-reconfig configuration directive in your Sentinel configuration",
                        );
                        return;
                    }
                    // Script configuration is validated here; execution belongs
                    // to the bounded monitor task queue.
                    if raw.iter().any(|b| b.is_ascii_control())
                        || (!raw.is_empty() && !executable(&text(raw)))
                    {
                        resp::error(
                            out,
                            "-ERR Notification script seems non existing or non executable",
                        );
                        return;
                    }
                    if key == "notification-script" {
                        m.notification_script = text(raw);
                    } else {
                        m.reconfig_script = text(raw);
                    }
                }
                _ => {
                    resp::error(
                        out,
                        &format!(
                            "-ERR Unknown option or number of arguments for SENTINEL SET '{}'",
                            text(a.at(i))
                        ),
                    );
                    return;
                }
            }
            i += 2;
        }
        self.save_reply(s, out);
    }
    fn config(&self, s: &mut State, a: Args<'_>, version: RespVersion, out: &mut Vec<u8>) {
        if a.at(2).eq_ignore_ascii_case(b"GET") {
            let rows = s
                .config
                .iter()
                .filter(|(k, _)| {
                    a.tail(3).any(|p| {
                        crate::commands::scan::config_pattern_matches(
                            &p.to_ascii_lowercase(),
                            k.as_bytes(),
                        )
                    })
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect::<Vec<_>>();
            map(out, version, &rows);
        } else if a.at(2).eq_ignore_ascii_case(b"SET") && a.len() >= 5 {
            if a.len().is_multiple_of(2) {
                resp::error(
                    out,
                    "-ERR wrong number of arguments for 'sentinel|config' command",
                );
                return;
            }
            let mut next = s.config.clone();
            let mut seen = std::collections::BTreeSet::new();
            for i in (3..a.len()).step_by(2) {
                let key = text(a.at(i)).to_ascii_lowercase();
                let value = text(a.at(i + 1));
                let valid = match key.as_str() {
                    "resolve-hostnames" | "announce-hostnames" | "tls-verify-hostnames" => {
                        value.eq_ignore_ascii_case("yes") || value.eq_ignore_ascii_case("no")
                    }
                    "announce-port" => value.parse::<u16>().is_ok(),
                    "loglevel" => ["debug", "verbose", "notice", "warning", "nothing"]
                        .contains(&value.as_str()),
                    "announce-ip" | "sentinel-user" | "sentinel-pass" => {
                        !value.bytes().any(|b| b.is_ascii_control())
                    }
                    _ => false,
                };
                if !next.contains_key(&key) {
                    resp::error(
                        out,
                        &format!(
                            "-ERR Invalid argument '{}' to SENTINEL CONFIG SET",
                            text(a.at(i))
                        ),
                    );
                    return;
                }
                if !seen.insert(key.clone()) {
                    resp::error(
                        out,
                        &format!(
                            "-ERR Duplicate argument '{}' to SENTINEL CONFIG SET",
                            text(a.at(i))
                        ),
                    );
                    return;
                }
                if !valid {
                    resp::error(
                        out,
                        &format!(
                            "-ERR Invalid value '{}' to SENTINEL CONFIG SET '{}'",
                            value, key
                        ),
                    );
                    return;
                }
                next.insert(key, value);
            }
            s.config = next;
            self.save_reply(s, out);
        } else {
            resp::error(
                out,
                "-ERR Only SENTINEL CONFIG GET <param> [<param> <param> ...] / SET <param> <value> [<param> <value> ...] are supported.",
            );
        }
    }
}

fn executable(path: &str) -> bool {
    let Ok(metadata) = fs::metadata(path) else {
        return false;
    };
    if !metadata.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}
fn arity_error(out: &mut Vec<u8>, sub: &[u8]) {
    arity(out, sub);
}
