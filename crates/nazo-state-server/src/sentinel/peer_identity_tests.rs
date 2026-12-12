//! Real monitor scheduling against one loopback endpoint with two monitor identities.
use super::*;
use crate::{
    resp::{self, Args},
    resp_codec::{self, Frame, Limits, RespVersion},
    sentinel::{CONFIG, Options},
};
use std::{
    fs::{self, File},
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread::JoinHandle,
};

fn isolated(name: &str, run: impl FnOnce()) {
    const KEY: &str = "NAZO_SENTINEL_PEER_IDENTITY_ORACLE";
    if std::env::var(KEY).as_deref() == Ok(name) {
        run();
        return;
    }
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("sentinel::monitor::peer_identity_tests::{name}"),
            "--nocapture",
        ])
        .env(KEY, name)
        .env("RUST_TEST_THREADS", "1")
        .status()
        .unwrap();
    assert!(
        status.success(),
        "isolated Sentinel oracle {name}: {status}"
    );
}

#[derive(Clone, Default, Debug)]
struct Observations {
    connections: usize,
    rejected: usize,
    info: BTreeMap<String, usize>,
    active: BTreeMap<String, usize>,
}

struct Connection {
    observations: Arc<Mutex<Observations>>,
    user: String,
}

impl Connection {
    fn new(observations: Arc<Mutex<Observations>>) -> Self {
        let user = "anonymous".to_owned();
        *observations
            .lock()
            .unwrap()
            .active
            .entry(user.clone())
            .or_default() += 1;
        Self { observations, user }
    }

    fn authenticate(&mut self, user: String) {
        let mut observations = self.observations.lock().unwrap();
        *observations.active.get_mut(&self.user).unwrap() -= 1;
        *observations.active.entry(user.clone()).or_default() += 1;
        self.user = user;
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        let mut observations = self
            .observations
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        *observations.active.get_mut(&self.user).unwrap() -= 1;
    }
}

struct Node {
    address: Address,
    observations: Arc<Mutex<Observations>>,
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

fn request(
    socket: &mut TcpStream,
    input: &mut Vec<u8>,
    decoder: &mut resp_codec::Decoder,
    stop: &AtomicBool,
) -> io::Result<Option<Vec<Vec<u8>>>> {
    while !stop.load(Ordering::Acquire) {
        if let Some((frame, consumed)) = decoder
            .decode(
                input,
                RespVersion::Resp2,
                Limits {
                    max_frame: 64 * 1024,
                    max_bulk: 64 * 1024,
                    max_items: 64,
                },
            )
            .map_err(io::Error::other)?
        {
            let Frame::Array(words) = frame else {
                return Err(io::Error::other("expected command array"));
            };
            let words = words
                .into_iter()
                .map(|word| match word {
                    Frame::Bulk(value) => Ok(value.to_vec()),
                    _ => Err(io::Error::other("expected command bulk argument")),
                })
                .collect::<io::Result<Vec<_>>>()?;
            input.drain(..consumed);
            return Ok(Some(words));
        }
        let mut bytes = [0; 4096];
        match socket.read(&mut bytes) {
            Ok(0) => return Ok(None),
            Ok(n) => input.extend_from_slice(&bytes[..n]),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) => {}
            Err(error) => return Err(error),
        }
    }
    Ok(None)
}

fn command_name(base: &str, user: &str) -> String {
    if user == "anonymous" {
        base.to_owned()
    } else {
        format!("{base}_{}", user.to_ascii_uppercase())
    }
}

fn serve(mut socket: TcpStream, observations: Arc<Mutex<Observations>>, stop: Arc<AtomicBool>) {
    socket
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    socket
        .set_write_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    socket.set_nodelay(true).unwrap();
    let mut input = Vec::new();
    let mut decoder = resp_codec::Decoder::default();
    let mut connection = Connection::new(observations.clone());
    while let Ok(Some(words)) = request(&mut socket, &mut input, &mut decoder, &stop) {
        let mut reply = Vec::new();
        if words.len() == 3
            && words[0] == b"AUTH"
            && matches!(words[1].as_slice(), b"alpha" | b"beta" | b"gamma")
            && words[2] == [words[1].as_slice(), b"-pass"].concat()
        {
            connection.authenticate(String::from_utf8(words[1].clone()).unwrap());
            reply.extend_from_slice(b"+OK\r\n");
        } else if words.len() == 1 && words[0] == command_name("PING", &connection.user).as_bytes()
        {
            reply.extend_from_slice(b"+PONG\r\n");
        } else if words.len() == 1 && words[0] == command_name("INFO", &connection.user).as_bytes()
        {
            *observations
                .lock()
                .unwrap()
                .info
                .entry(connection.user.clone())
                .or_default() += 1;
            let info = format!(
                "role:master\r\nrun_id:5555555555555555555555555555555555555555\r\nauth_context:{}\r\n",
                connection.user
            );
            resp::bulk(&mut reply, Some(info.as_bytes()));
        } else if words.len() == 3
            && words[0] == command_name("PUBLISH", &connection.user).as_bytes()
        {
            reply.extend_from_slice(b":0\r\n");
        } else if words.len() == 2 && words[0] == b"SUBSCRIBE" && words[1] == b"__sentinel__:hello"
        {
            reply.extend_from_slice(b"*3\r\n");
            resp::bulk(&mut reply, Some(b"subscribe"));
            resp::bulk(&mut reply, Some(b"__sentinel__:hello"));
            resp::int(&mut reply, 1);
        } else {
            observations.lock().unwrap().rejected += 1;
            reply.extend_from_slice(b"-ERR wrong monitor authentication or command rename\r\n");
        }
        if socket.write_all(&reply).is_err() {
            return;
        }
    }
}

impl Node {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = Address::new(socket.ip().to_string(), socket.port()).unwrap();
        let observations = Arc::new(Mutex::new(Observations::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let child_stop = stop.clone();
        let child_observations = observations.clone();
        let worker = thread::spawn(move || {
            let mut connections = Vec::new();
            while !child_stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((socket, _)) => {
                        child_observations.lock().unwrap().connections += 1;
                        let observations = child_observations.clone();
                        let stop = child_stop.clone();
                        connections.push(thread::spawn(move || serve(socket, observations, stop)));
                    }
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1));
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(error) => panic!("loopback accept: {error}"),
                }
            }
            for connection in connections {
                connection.join().unwrap();
            }
        });
        Self {
            address,
            observations,
            stop,
            worker: Some(worker),
        }
    }
}

impl Drop for Node {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

struct Harness {
    sentinel: Option<Arc<Sentinel>>,
    node: Node,
    directory: PathBuf,
}

fn call(this: &Sentinel, words: &[&str]) {
    let mut bytes = Vec::new();
    let spans = words
        .iter()
        .map(|word| {
            let start = bytes.len();
            bytes.extend_from_slice(word.as_bytes());
            (start, bytes.len())
        })
        .collect::<Vec<_>>();
    let mut reply = Vec::new();
    assert!(this.command(
        Args::from_spans(&bytes, &spans),
        RespVersion::Resp2,
        &mut reply
    ));
    assert_eq!(reply, b"+OK\r\n", "configuration command {words:?}");
}

fn wait_until(mut ready: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !ready() {
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(1));
    }
    true
}

fn configure_identity(this: &Sentinel, monitor: &str, user: &str) {
    call(
        this,
        &[
            "SENTINEL",
            "SET",
            monitor,
            "auth-user",
            user,
            "auth-pass",
            &format!("{user}-pass"),
            "rename-command",
            "PING",
            &command_name("PING", user),
            "rename-command",
            "INFO",
            &command_name("INFO", user),
            "rename-command",
            "PUBLISH",
            &command_name("PUBLISH", user),
        ],
    );
}

impl Harness {
    fn new(distinct_auth: bool) -> Self {
        let directory = std::env::temp_dir().join(format!(
            "nazo-sentinel-peer-identity-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&directory).unwrap();
        let file = directory.join("state.json");
        assert!(
            CONFIG
                .set(Options {
                    file: file.clone(),
                    deny_scripts: true
                })
                .is_ok()
        );
        let node = Node::new();
        let sentinel = Arc::new(Sentinel {
            state: Mutex::new(State::default()),
            address: "127.0.0.1:26379".parse().unwrap(),
            channels: Default::default(),
            scripts: Default::default(),
            lifecycle: Default::default(),
            unsynced: AtomicBool::new(false),
            _file_lock: File::create(file.with_extension("lock")).unwrap(),
        });
        sentinel.save(&sentinel.state.lock().unwrap()).unwrap();
        let period = if distinct_auth { "50" } else { "60000" };
        call(
            &sentinel,
            &[
                "SENTINEL",
                "DEBUG",
                "PING-PERIOD",
                period,
                "INFO-PERIOD",
                period,
            ],
        );
        for name in ["alpha", "beta"] {
            call(
                &sentinel,
                &[
                    "SENTINEL",
                    "MONITOR",
                    name,
                    "127.0.0.1",
                    &node.address.port.to_string(),
                    "1",
                ],
            );
            call(
                &sentinel,
                &["SENTINEL", "SET", name, "down-after-milliseconds", "60000"],
            );
            if distinct_auth {
                configure_identity(&sentinel, name, name);
            }
        }
        // Configuration is complete before starting the production loop; no
        // test-written peer cache or alternative polling path is involved.
        start(Arc::downgrade(&sentinel)).unwrap();
        Self {
            sentinel: Some(sentinel),
            node,
            directory,
        }
    }

    fn sentinel(&self) -> &Sentinel {
        self.sentinel.as_ref().unwrap()
    }

    fn monitor_as(&self, monitor: &str, user: &str) {
        call(
            self.sentinel(),
            &[
                "SENTINEL",
                "MONITOR",
                monitor,
                "127.0.0.1",
                &self.node.address.port.to_string(),
                "1",
            ],
        );
        configure_identity(self.sentinel(), monitor, user);
    }

    fn observations(&self) -> Observations {
        self.node.observations.lock().unwrap().clone()
    }

    fn info_matches(&self, monitor: &str, user: &str) -> bool {
        self.sentinel().state.lock().unwrap().masters[monitor]
            .node
            .info
            .as_ref()
            .is_some_and(|info| info.contains(&format!("auth_context:{user}\r\n")))
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        if let Some(sentinel) = self.sentinel.take() {
            sentinel
                .state
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .masters
                .clear();
            let weak = Arc::downgrade(&sentinel);
            drop(sentinel);
            let _ = wait_until(|| weak.strong_count() == 0);
        }
        let _ = fs::remove_dir_all(&self.directory);
    }
}

#[test]
fn same_address_monitors_each_receive_health_and_info() {
    isolated("same_address_monitors_each_receive_health_and_info", || {
        let harness = Harness::new(false);
        let both_observed = wait_until(|| {
            let state = harness.sentinel().state.lock().unwrap();
            ["alpha", "beta"].iter().all(|name| {
                let m = &state.masters[*name];
                m.node.last_ok.is_some() && m.node.info.is_some()
            })
        });
        let alpha_observed = harness.sentinel().state.lock().unwrap().masters["alpha"]
            .node
            .info
            .is_some();
        assert!(alpha_observed, "the loopback peer must be healthy");
        assert!(
            both_observed,
            "both accepted monitor identities must receive the healthy peer's observations"
        );
        let observations = harness.node.observations.lock().unwrap().clone();
        assert_eq!(observations.rejected, 0);
        assert_eq!(
            observations.connections, 4,
            "each monitor owns one reused command and one subscription connection"
        );
    });
}

#[test]
fn same_address_monitors_keep_auth_rename_and_connection_reuse() {
    isolated(
        "same_address_monitors_keep_auth_rename_and_connection_reuse",
        || {
            let harness = Harness::new(true);
            let repeated = wait_until(|| {
                let observations = harness.node.observations.lock().unwrap();
                ["alpha", "beta"]
                    .iter()
                    .all(|name| observations.info.get(*name).copied().unwrap_or(0) >= 4)
            });
            assert!(
                repeated,
                "both monitor identities must complete repeated probe rounds"
            );
            let state = harness.sentinel().state.lock().unwrap().clone();
            for name in ["alpha", "beta"] {
                assert!(
                    state.masters[name]
                        .node
                        .info
                        .as_ref()
                        .unwrap()
                        .contains(&format!("auth_context:{name}\r\n")),
                    "INFO must retain the monitor's own auth and rename context"
                );
            }
            let observations = harness.node.observations.lock().unwrap().clone();
            assert_eq!(
                observations.rejected, 0,
                "commands must use their own auth and rename settings"
            );
            assert_eq!(
                observations.connections, 4,
                "repeated probes must reuse each monitor's own pair of connections"
            );

            configure_identity(harness.sentinel(), "alpha", "gamma");
            assert!(
                wait_until(|| {
                    let observations = harness.observations();
                    observations.info.get("gamma").copied().unwrap_or(0) >= 4
                        && observations.active.get("alpha").copied().unwrap_or(0) == 0
                        && harness.info_matches("alpha", "gamma")
                }),
                "auth/rename changes must replace only that monitor's connections and observations"
            );
            let observations = harness.observations();
            assert_eq!(observations.connections, 6);
            assert_eq!(observations.active.get("beta"), Some(&2));
            assert_eq!(observations.active.get("gamma"), Some(&2));
            assert_eq!(observations.rejected, 0);

            call(harness.sentinel(), &["SENTINEL", "REMOVE", "beta"]);
            assert!(
                wait_until(|| harness
                    .observations()
                    .active
                    .get("beta")
                    .copied()
                    .unwrap_or(0)
                    == 0),
                "removing a monitored name must drop its command and subscription sockets"
            );
            let removed = harness.observations();
            assert_eq!(removed.active.get("gamma"), Some(&2));
            assert_eq!(
                removed.connections, 6,
                "removing beta must retain alpha's gamma-auth connections"
            );

            let prior_beta = removed.info.get("beta").copied().unwrap_or(0);
            harness.monitor_as("beta", "beta");
            assert!(
                wait_until(|| {
                    harness
                        .observations()
                        .info
                        .get("beta")
                        .copied()
                        .unwrap_or(0)
                        >= prior_beta + 4
                        && harness.info_matches("beta", "beta")
                }),
                "re-adding a name after removal must acquire fresh observations"
            );
            let readded = harness.observations();
            assert_eq!(readded.active.get("beta"), Some(&2));
            assert_eq!(readded.active.get("gamma"), Some(&2));
            let prior_gamma = readded.info.get("gamma").copied().unwrap_or(0);
            let prior_beta = readded.info.get("beta").copied().unwrap_or(0);
            assert!(wait_until(|| {
                let observations = harness.observations();
                observations.info.get("beta").copied().unwrap_or(0) >= prior_beta + 4
                    && observations.info.get("gamma").copied().unwrap_or(0) >= prior_gamma + 4
            }));
            let reused = harness.observations();
            assert_eq!(
                reused.connections, readded.connections,
                "stable re-added monitors must reuse their connections"
            );
            assert_eq!(reused.rejected, 0);

            call(harness.sentinel(), &["SENTINEL", "REMOVE", "alpha"]);
            call(harness.sentinel(), &["SENTINEL", "REMOVE", "beta"]);
            assert!(
                wait_until(|| harness.observations().active.values().sum::<usize>() == 0),
                "all removed monitor caches must shrink while Sentinel itself remains alive"
            );
        },
    );
}
