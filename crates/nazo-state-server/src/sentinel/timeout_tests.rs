//! A committed promotion cannot become an aborted election when reconfiguration expires.
use super::*;
use crate::{
    resp::{self, Args},
    resp_codec::RespVersion,
    sentinel::{CONFIG, Options},
};
use std::{
    fs::{self, File},
    net::TcpListener,
    path::PathBuf,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

// CONFIG is process-wide and enables Sentinel mode. Give each oracle its own
// process so an all-library run cannot change unrelated service tests' mode.
fn isolated(name: &str, run: impl FnOnce()) {
    const KEY: &str = "NAZO_SENTINEL_TIMEOUT_ORACLE";
    if std::env::var(KEY).as_deref() == Ok(name) {
        run();
        return;
    }
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &format!("sentinel::monitor::timeout_tests::{name}"),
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

struct Fixture {
    sentinel: Option<Sentinel>,
    directory: PathBuf,
    listeners: [TcpListener; 3],
    old: Address,
    target: Address,
    waiting: Address,
}

impl Fixture {
    fn new(promoted: bool, expired: bool) -> Self {
        let directory = std::env::temp_dir().join(format!(
            "nazo-sentinel-timeout-{}-{}",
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
                    deny_scripts: true,
                })
                .is_ok()
        );
        // Reserve every address. An expired phase must finish without sending
        // another reconfiguration command to the available, still-pending peer.
        let listeners: [TcpListener; 3] = std::array::from_fn(|_| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            listener
        });
        let [old, target, waiting] = listeners.each_ref().map(|listener| {
            let address = listener.local_addr().unwrap();
            Address::new(address.ip().to_string(), address.port()).unwrap()
        });
        let now = Instant::now();
        let node = |address: Address, role: &str| {
            let mut n = Instance::new(address);
            n.last_ok = Some(now);
            n.info_at = Some(now);
            n.disconnected = false;
            n.role = role.into();
            n
        };
        let mut slave = node(waiting.clone(), "slave");
        slave.master = Some(old.clone());
        slave.link_up = true;
        let m = Master {
            incarnation: 1,
            node: node(old.clone(), "master"),
            quorum: 1,
            down_after: 60_000,
            failover_timeout: if expired { 1_000 } else { 60_000 },
            parallel_syncs: 1,
            config_epoch: if promoted { 7 } else { 6 },
            promoted_address: promoted.then(|| target.clone()),
            vote_epoch: 7,
            voted_for: "a".repeat(40),
            auth_user: String::new(),
            auth_pass: String::new(),
            renamed: BTreeMap::new(),
            notification_script: String::new(),
            reconfig_script: String::new(),
            replicas: [
                (
                    target.label(),
                    node(target.clone(), if promoted { "master" } else { "slave" }),
                ),
                (waiting.label(), slave),
            ]
            .into_iter()
            .collect(),
            sentinels: BTreeMap::new(),
            objective_down: Some(now),
            failover: Some(Failover {
                epoch: 7,
                target: target.clone(),
                started: if expired {
                    now - Duration::from_secs(2)
                } else {
                    now
                },
                forced: false,
                promoted,
                phase: if promoted {
                    "reconf_slaves"
                } else {
                    "wait_promotion"
                },
            }),
            last_attempt: Some(now),
        };
        let mut state = State {
            incarnation_counter: 1,
            id: "a".repeat(40),
            epoch: 7,
            masters: [("group".into(), m)].into_iter().collect(),
            ..State::default()
        };
        state.debug.insert("SLAVE-RECONF-TIMEOUT".into(), 60_000);
        let sentinel = Sentinel {
            state: Mutex::new(state),
            address: "127.0.0.1:26379".parse().unwrap(),
            channels: Default::default(),
            scripts: Default::default(),
            lifecycle: Default::default(),
            unsynced: AtomicBool::new(false),
            _file_lock: File::create(file.with_extension("lock")).unwrap(),
        };
        sentinel.save(&sentinel.state.lock().unwrap()).unwrap();
        Self {
            sentinel: Some(sentinel),
            directory,
            listeners,
            old,
            target,
            waiting,
        }
    }

    fn sentinel(&self) -> &Sentinel {
        self.sentinel.as_ref().unwrap()
    }

    fn no_network_commands(&self) {
        for listener in &self.listeners {
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                io::ErrorKind::WouldBlock,
                "an expired or already completed phase must not send another command"
            );
        }
    }

    fn persisted(&self) -> State {
        serde_json::from_slice(&fs::read(self.directory.join("state.json")).unwrap()).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.sentinel.take();
        let _ = fs::remove_dir_all(&self.directory);
    }
}

fn assert_advertised(this: &Sentinel, target: &Address, epoch: u64) {
    let hello = this.hello_message("group").expect("durable hello");
    let fields = hello.split(',').collect::<Vec<_>>();
    assert_eq!(
        (fields[5], fields[6], fields[7]),
        (
            target.host.as_str(),
            target.port.to_string().as_str(),
            epoch.to_string().as_str()
        )
    );
    assert_master_lookup(this, target);
}

fn assert_master_lookup(this: &Sentinel, target: &Address) {
    let bytes = b"SENTINELGET-MASTER-ADDR-BY-NAMEgroup";
    let spans = [(0, 8), (8, 31), (31, 36)];
    let mut expected = b"*2\r\n".to_vec();
    resp::bulk(&mut expected, Some(target.host.as_bytes()));
    resp::bulk(&mut expected, Some(target.port.to_string().as_bytes()));
    for version in [RespVersion::Resp2, RespVersion::Resp3] {
        let mut reply = Vec::new();
        assert!(this.command(Args::from_spans(bytes, &spans), version, &mut reply));
        assert_eq!(reply, expected, "master lookup and HELLO must agree");
    }
}

fn assert_reopened(fixture: &mut Fixture, target: &Address, epoch: u64) {
    // Reopen through production recovery. Its monitor owns only a Weak
    // reference; empty the live catalog afterward and wait for release
    // before deleting the temporary state, including on Windows.
    fixture.sentinel.take();
    let reopened = Sentinel::open("127.0.0.1:26379".parse().unwrap(), Default::default())
        .unwrap()
        .unwrap();
    assert_advertised(&reopened, target, epoch);
    {
        let mut state = reopened.state.lock().unwrap();
        assert_eq!(state.masters["group"].node.address, *target);
        assert_eq!(state.masters["group"].config_epoch, epoch);
        assert!(state.masters["group"].promoted_address.is_none());
        state.masters.clear();
    }
    let weak = Arc::downgrade(&reopened);
    drop(reopened);
    let deadline = Instant::now() + Duration::from_secs(5);
    while weak.strong_count() != 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        weak.strong_count(),
        0,
        "reopened monitor must release its owner"
    );
}

#[test]
fn promoted_timeout_keeps_committed_topology_and_reopen_agreement() {
    isolated(
        "promoted_timeout_keeps_committed_topology_and_reopen_agreement",
        || {
            let mut fixture = Fixture::new(true, true);
            let this = fixture.sentinel();
            assert_advertised(this, &fixture.target, 7);
            advance(this, "group", &mut BTreeMap::new());
            {
                let state = this.state.lock().unwrap();
                let m = &state.masters["group"];
                assert_eq!(
                    m.node.address, fixture.target,
                    "a durable promotion cannot be aborted by the later reconfiguration deadline"
                );
                assert!(m.failover.is_none());
                assert!(m.promoted_address.is_none());
                assert_eq!(m.config_epoch, 7);
                assert!(m.replicas.values().any(|n| n.address == fixture.old));
                assert!(m.replicas.values().any(|n| {
                    n.address == fixture.waiting && n.master.as_ref() == Some(&fixture.old)
                }));
            }
            fixture.no_network_commands();
            assert_advertised(this, &fixture.target, 7);
            let saved = fixture.persisted();
            assert_eq!(saved.masters["group"].node.address, fixture.target);
            assert_eq!(saved.masters["group"].config_epoch, 7);
            assert!(saved.masters["group"].promoted_address.is_none());

            let target = fixture.target.clone();
            assert_reopened(&mut fixture, &target, 7);
        },
    );
}

#[test]
fn promoted_timeout_save_failure_preserves_durable_recovery_target() {
    isolated(
        "promoted_timeout_save_failure_preserves_durable_recovery_target",
        || {
            let mut fixture = Fixture::new(true, true);
            let this = fixture.sentinel();
            let temporary_path = fixture.directory.join("state.tmp");
            fs::create_dir(&temporary_path).unwrap();
            advance(this, "group", &mut BTreeMap::new());
            {
                let state = this.state.lock().unwrap();
                let m = &state.masters["group"];
                assert_eq!(
                    m.node.address, fixture.target,
                    "failure to rewrite the completed topology cannot revoke its durable promotion"
                );
                assert!(m.failover.is_none());
                assert!(m.promoted_address.is_none());
                assert_eq!(m.config_epoch, 7);
            }
            assert!(this.unsynced.load(Ordering::Acquire));
            assert!(this.hello_message("group").is_none());
            assert_master_lookup(this, &fixture.target);
            fixture.no_network_commands();

            // The failed rewrite left the committed promotion marker intact.
            // Recovery must choose the same target from either representation.
            let saved = fixture.persisted();
            assert_eq!(saved.masters["group"].node.address, fixture.old);
            assert_eq!(saved.masters["group"].config_epoch, 7);
            assert_eq!(
                saved.masters["group"].promoted_address.as_ref(),
                Some(&fixture.target)
            );
            fs::remove_dir(&temporary_path).unwrap();
            let target = fixture.target.clone();
            assert_reopened(&mut fixture, &target, 7);
        },
    );
}

#[test]
fn unpromoted_timeout_aborts_without_publishing_candidate() {
    isolated(
        "unpromoted_timeout_aborts_without_publishing_candidate",
        || {
            let fixture = Fixture::new(false, true);
            let this = fixture.sentinel();
            let initial = this.state.lock().unwrap().clone();
            for phase in ["wait_start", "wait_promotion"] {
                {
                    let mut state = this.state.lock().unwrap();
                    *state = initial.clone();
                    state
                        .masters
                        .get_mut("group")
                        .unwrap()
                        .failover
                        .as_mut()
                        .unwrap()
                        .phase = phase;
                }
                advance(this, "group", &mut BTreeMap::new());
                let state = this.state.lock().unwrap();
                let m = &state.masters["group"];
                assert!(m.failover.is_none());
                assert!(m.promoted_address.is_none());
                assert_eq!(m.node.address, fixture.old);
                assert_eq!(m.config_epoch, 6);
                drop(state);
                assert_advertised(this, &fixture.old, 6);
            }
            fixture.no_network_commands();
        },
    );
}

#[test]
fn promoted_reconfiguration_completes_before_timeout() {
    isolated("promoted_reconfiguration_completes_before_timeout", || {
        let fixture = Fixture::new(true, false);
        let this = fixture.sentinel();
        {
            let mut state = this.state.lock().unwrap();
            let m = state.masters.get_mut("group").unwrap();
            for n in std::iter::once(&mut m.node).chain(m.replicas.values_mut()) {
                if n.address != fixture.target {
                    n.role = "slave".into();
                    n.master = Some(fixture.target.clone());
                    n.link_up = true;
                }
            }
        }
        advance(this, "group", &mut BTreeMap::new());
        let state = this.state.lock().unwrap();
        let m = &state.masters["group"];
        assert!(m.failover.is_none());
        assert!(m.promoted_address.is_none());
        assert_eq!(m.node.address, fixture.target);
        assert_eq!(m.config_epoch, 7);
        drop(state);
        fixture.no_network_commands();
        assert_advertised(this, &fixture.target, 7);
        let saved = fixture.persisted();
        assert_eq!(saved.masters["group"].node.address, fixture.target);
        assert!(saved.masters["group"].promoted_address.is_none());
    });
}
