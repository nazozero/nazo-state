//! Common real-runtime lifecycle oracle. The first test intentionally fails on
//! the frozen parent, after cleanup; it must not be merged without a lifecycle fix.
use crate::{
    admission,
    engine::{EngineSource, Memory},
    reactor, runtime,
    session::Waiters,
};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::{Arc, Condvar, Mutex, Weak, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

// Deadlines bound failures; all successful ordering uses socket/channel events,
// condition variables, thread-exit witnesses and joins, never sleeps.
const GUARD: Duration = Duration::from_secs(30);
const REACTOR: &str = "f-shutdown-reactor";
const RECEIVER: &str = "nazo-replica";
const SHUTDOWN: &str = "nazo-shutdown";
const LUA: &str = "nazo-lua";

#[path = "follower_shutdown_connected_tests.rs"]
mod connected;

#[derive(Clone, Debug, Default, serde::Serialize)]
struct Counts {
    entered: usize,
    exited: usize,
    active: usize,
    thread_entered: usize,
    thread_exited: usize,
}

#[derive(Clone, Debug, serde::Serialize)]
struct ReceiveResult {
    kind: String,
    raw_os_error: Option<i32>,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
struct State {
    owners: BTreeMap<&'static str, Counts>,
    events: Vec<String>,
    ready: bool,
    reactor_returned: bool,
    upstream_ping: bool,
    source_dropped: bool,
    runtime_join_complete: bool,
    lua_cleanup: Option<&'static str>,
    receive_results: Vec<ReceiveResult>,
}

#[derive(Default)]
struct Trace {
    state: Mutex<State>,
    changed: Condvar,
}

impl Trace {
    fn record(&self, event: impl Into<String>, edit: impl FnOnce(&mut State)) {
        let mut state = self.state.lock().unwrap();
        edit(&mut state);
        state.events.push(event.into());
        self.changed.notify_all();
    }

    fn snapshot(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    fn wait(&self, label: &str, ready: impl Fn(&State) -> bool) -> io::Result<()> {
        let deadline = Instant::now() + GUARD;
        let mut state = self.state.lock().unwrap();
        while !ready(&state) {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(io::Error::other(format!(
                    "lifecycle guard expired: {label}; trace={state:?}"
                )));
            }
            state = self.changed.wait_timeout(state, remaining).unwrap().0;
        }
        Ok(())
    }

    fn wait_thread(&self, owner: &'static str) -> io::Result<()> {
        self.wait(owner, |state| {
            state.owners.get(owner).is_some_and(|counts| {
                counts.thread_entered > 0
                    && counts.thread_exited == counts.thread_entered
                    && counts.active == 0
            })
        })
    }
}

struct ThreadExit {
    trace: Arc<Trace>,
    owner: &'static str,
}

impl Drop for ThreadExit {
    fn drop(&mut self) {
        self.trace
            .record(format!("thread_exit:{}", self.owner), |state| {
                state.owners.entry(self.owner).or_default().thread_exited += 1;
            });
    }
}

thread_local! {
    // This witness owns only Trace, never the source or shared runtime. Its Drop
    // runs at actual thread exit, after the worker closure's source Arc drops.
    static THREAD_EXIT: RefCell<Option<ThreadExit>> = const { RefCell::new(None) };
}

// A pure test observation of the real socket path. It changes no result, retry,
// epoch, callback or transport and is inert outside an instrumented source.
pub(super) fn record_receive_result(result: &io::Result<()>) {
    THREAD_EXIT.with(|slot| {
        if let Some(witness) = slot.borrow().as_ref() {
            let (kind, raw_os_error) = match result {
                Ok(()) => ("Ok".to_owned(), None),
                Err(error) => (format!("{:?}", error.kind()), error.raw_os_error()),
            };
            witness
                .trace
                .record(format!("receive_result:{kind}"), |state| {
                    state
                        .receive_results
                        .push(ReceiveResult { kind, raw_os_error });
                });
        }
    });
}

struct ViewScope {
    trace: Arc<Trace>,
    owner: &'static str,
}

impl Drop for ViewScope {
    fn drop(&mut self) {
        self.trace
            .record(format!("view_exit:{}", self.owner), |state| {
                let counts = state.owners.entry(self.owner).or_default();
                counts.active -= 1;
                counts.exited += 1;
            });
    }
}

struct ObservedSource {
    store: Memory,
    trace: Arc<Trace>,
}

impl EngineSource for ObservedSource {
    type View<'a>
        = Memory
    where
        Self: 'a;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        let current = thread::current();
        let owner = match current.name() {
            Some(REACTOR) => REACTOR,
            Some(RECEIVER) => RECEIVER,
            Some(SHUTDOWN) => SHUTDOWN,
            Some(LUA) => LUA,
            _ => "caller",
        };
        if owner != "caller" {
            THREAD_EXIT.with(|slot| {
                let mut slot = slot.borrow_mut();
                if slot.is_none() {
                    self.trace.record(format!("thread_enter:{owner}"), |state| {
                        state.owners.entry(owner).or_default().thread_entered += 1;
                    });
                    *slot = Some(ThreadExit {
                        trace: self.trace.clone(),
                        owner,
                    });
                }
            });
        }
        self.trace.record(format!("view_enter:{owner}"), |state| {
            let counts = state.owners.entry(owner).or_default();
            counts.entered += 1;
            counts.active += 1;
        });
        let _scope = ViewScope {
            trace: self.trace.clone(),
            owner,
        };
        run(&self.store)
    }
}

impl Drop for ObservedSource {
    fn drop(&mut self) {
        self.trace
            .record("source_drop", |state| state.source_dropped = true);
    }
}

fn require(condition: bool, message: impl Into<String>) -> io::Result<()> {
    if condition {
        Ok(())
    } else {
        Err(io::Error::other(message.into()))
    }
}

fn command(stream: &mut TcpStream, words: &[&[u8]]) -> io::Result<()> {
    let mut frame = format!("*{}\r\n", words.len()).into_bytes();
    for word in words {
        write!(frame, "${}\r\n", word.len())?;
        frame.extend_from_slice(word);
        frame.extend_from_slice(b"\r\n");
    }
    stream.write_all(&frame)
}

fn connect(address: SocketAddr) -> io::Result<TcpStream> {
    let stream = TcpStream::connect_timeout(&address, GUARD)?;
    stream.set_read_timeout(Some(GUARD))?;
    stream.set_write_timeout(Some(GUARD))?;
    Ok(stream)
}

fn reply(stream: &mut TcpStream, expected: &[u8]) -> io::Result<()> {
    let mut actual = vec![0; expected.len()];
    stream.read_exact(&mut actual)?;
    require(
        actual == expected,
        format!("unexpected wire reply: {actual:?}"),
    )
}

fn shutdown_now(stream: &mut TcpStream) -> io::Result<()> {
    command(stream, &[b"SHUTDOWN", b"NOW"])?;
    let mut response = [0; 128];
    match stream.read(&mut response) {
        Ok(0) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::ConnectionReset => Ok(()),
        Ok(size) => Err(io::Error::other(format!(
            "SHUTDOWN returned bytes instead of closing: {:?}",
            &response[..size]
        ))),
        Err(error) => Err(error),
    }
}

struct Upstream {
    address: SocketAddr,
    release: mpsc::Sender<()>,
    finished: mpsc::Receiver<io::Result<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Upstream {
    fn start(trace: Arc<Trace>) -> io::Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let (release, released) = mpsc::channel();
        let (finished, result) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("f-shutdown-upstream".into())
            .spawn(move || {
                let outcome = (|| {
                    let (mut stream, _) = listener.accept()?;
                    stream.set_read_timeout(Some(GUARD))?;
                    let mut ping = [0; b"*1\r\n$4\r\nPING\r\n".len()];
                    stream.read_exact(&mut ping)?;
                    require(ping == *b"*1\r\n$4\r\nPING\r\n", "upstream expected PING")?;
                    trace.record("upstream_ping_then_silence", |state| {
                        state.upstream_ping = true
                    });
                    // No PONG and no timeout-driven close. The controller first
                    // observes receiver exit, then releases this owned socket.
                    let _ = released.recv();
                    drop(stream);
                    Ok(())
                })();
                let _ = finished.send(outcome);
            })?;
        Ok(Self {
            address,
            release,
            finished: result,
            thread: Some(thread),
        })
    }

    fn finish(&mut self) -> io::Result<()> {
        if self.thread.is_none() {
            return Ok(());
        }
        let _ = self.release.send(());
        // Failure cleanup also unblocks accept if REPLICAOF never connected.
        let _ = TcpStream::connect_timeout(&self.address, GUARD);
        let outcome = self
            .finished
            .recv_timeout(GUARD)
            .map_err(io::Error::other)?;
        self.thread
            .take()
            .unwrap()
            .join()
            .map_err(|_| io::Error::other("upstream panicked"))?;
        outcome
    }
}

impl Drop for Upstream {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

#[derive(Debug, serde::Serialize)]
struct Observation {
    explicit_stop: bool,
    epoch_before_shutdown: u64,
    epoch_after_shutdown: u64,
    follower_active: bool,
    upstream: Option<SocketAddr>,
    source_strong_count: usize,
    trace: State,
}

impl Observation {
    fn receiver_released(&self) -> bool {
        self.epoch_after_shutdown != self.epoch_before_shutdown
            && self.trace.owners.get(RECEIVER).is_some_and(|counts| {
                counts.entered == 1
                    && counts.exited == 1
                    && counts.active == 0
                    && counts.thread_exited == 1
            })
    }
}

#[derive(Default)]
struct Probe {
    trace: Arc<Trace>,
    source: Weak<ObservedSource>,
    shared: Option<Arc<Waiters>>,
    owner: Option<runtime::Owner>,
    upstream: Option<Upstream>,
    address: Option<SocketAddr>,
    reactor: Option<JoinHandle<io::Result<()>>>,
    bound: bool,
    cleaned: bool,
}

impl Probe {
    fn start(&mut self) -> io::Result<()> {
        self.upstream = Some(Upstream::start(self.trace.clone())?);
        self.start_runtime()
    }

    fn start_runtime(&mut self) -> io::Result<()> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        self.address = Some(address);
        let broker = nazo_state::pubsub::PubSub::default();
        let (source, shared) = runtime::bind(
            ObservedSource {
                store: Memory::new(4),
                trace: self.trace.clone(),
            },
            address,
            broker.clone(),
        )?;
        self.source = Arc::downgrade(&source);
        self.shared = Some(shared.clone());
        self.owner = Some(runtime::Owner::new(shared.clone()));
        self.bound = true;
        let trace = self.trace.clone();
        self.reactor = Some(thread::Builder::new().name(REACTOR.into()).spawn(move || {
            #[cfg(feature = "lua")]
            let start_script = || crate::script::work::ensure(&source, &shared);
            let result = source.with_engine(|view| {
                reactor::run(
                    admission::Source::Listener(listener),
                    view,
                    &broker,
                    &shared,
                    8,
                    true,
                    #[cfg(feature = "lua")]
                    &start_script,
                    || {
                        trace.record("reactor_ready", |state| state.ready = true);
                        Ok(())
                    },
                )
            });
            // The test retains no external source Arc after this point. The
            // shared test handle is deliberately retained only for cleanup.
            drop(source);
            trace.record("reactor_returned", |state| state.reactor_returned = true);
            result
        })?);
        self.trace.wait("real reactor ready", |state| state.ready)
    }

    fn join_reactor(&mut self) -> io::Result<()> {
        if self.reactor.is_some() {
            self.trace.wait_thread(REACTOR)?;
            self.reactor
                .take()
                .unwrap()
                .join()
                .map_err(|_| io::Error::other("reactor panicked"))??;
        }
        Ok(())
    }

    fn observe(&mut self, explicit_stop: bool) -> io::Result<Observation> {
        let mut client = connect(self.address.unwrap())?;
        command(
            &mut client,
            &[b"SET", b"f-shutdown-source", b"native-memory"],
        )?;
        reply(&mut client, b"+OK\r\n")?;
        command(&mut client, &[b"GET", b"f-shutdown-source"])?;
        reply(&mut client, b"$13\r\nnative-memory\r\n")?;
        let upstream = self.upstream.as_ref().unwrap().address;
        let port = upstream.port().to_string();
        command(&mut client, &[b"REPLICAOF", b"127.0.0.1", port.as_bytes()])?;
        reply(&mut client, b"+OK\r\n")?;
        self.trace
            .wait("owned upstream received real PING", |state| {
                state.upstream_ping
            })?;
        let epoch_before_shutdown = self
            .shared
            .as_ref()
            .unwrap()
            .follower
            .state
            .lock()
            .unwrap()
            .epoch;
        self.observe_shutdown(client, upstream, epoch_before_shutdown, explicit_stop)
    }

    fn observe_shutdown(
        &mut self,
        mut client: TcpStream,
        expected_upstream: SocketAddr,
        epoch_before_shutdown: u64,
        explicit_stop: bool,
    ) -> io::Result<Observation> {
        shutdown_now(&mut client)?;
        drop(client);
        self.join_reactor()?;
        // The TLS witness rules out the shutdown callback's temporary strong
        // source owner, not merely its with_engine scope reaching its tail.
        self.trace.wait_thread(SHUTDOWN)?;
        let shared = self.shared.as_ref().unwrap();
        require(shared.shutdown.stopped(), "real SHUTDOWN did not finish")?;
        if explicit_stop {
            self.trace
                .record("explicit_stop_before_observation", |_| {});
            shared.follower.configure(None)?;
        }
        let follower_active = shared.follower.active();
        let upstream = shared.follower.role_view().upstream();
        let epoch_after_shutdown = shared.follower.state.lock().unwrap().epoch;
        if epoch_after_shutdown != epoch_before_shutdown {
            // A future fix may revoke the worker asynchronously. Once revoked,
            // wait for its causal completion instead of racing the scheduler.
            self.trace.wait_thread(RECEIVER)?;
        }
        let observation = Observation {
            explicit_stop,
            epoch_before_shutdown,
            epoch_after_shutdown,
            follower_active,
            upstream,
            source_strong_count: self.source.strong_count(),
            trace: self.trace.snapshot(),
        };
        if epoch_after_shutdown == epoch_before_shutdown {
            require(
                follower_active,
                "receiver epoch remained live without a replica role",
            )?;
            require(
                observation.upstream == Some(expected_upstream),
                "unexpected upstream after shutdown",
            )?;
            require(
                observation.source_strong_count > 0 && !observation.trace.source_dropped,
                "receiver did not retain a live source",
            )?;
            require(
                observation
                    .trace
                    .owners
                    .get(RECEIVER)
                    .is_some_and(|counts| {
                        counts.entered == 1 && counts.active == 1 && counts.thread_exited == 0
                    }),
                "receiver was not still in its original with_engine loop",
            )?;
        }
        self.trace.record("observation_complete", |_| {});
        Ok(observation)
    }

    fn cleanup(&mut self) -> io::Result<()> {
        self.cleanup_with_peer(|| Ok(()))
    }

    fn cleanup_with_peer(
        &mut self,
        cleanup_peer: impl FnOnce() -> io::Result<()>,
    ) -> io::Result<()> {
        if self.cleaned {
            return Ok(());
        }
        self.cleaned = true;
        let mut errors = Vec::new();
        let mut collect = |result: io::Result<()>| {
            if let Err(error) = result {
                errors.push(error.to_string());
            }
        };
        if let Some(shared) = self.shared.as_ref() {
            self.trace.record("cleanup_configure_none", |_| {});
            collect(shared.follower.configure(None));
            if self.trace.snapshot().owners.contains_key(RECEIVER) {
                collect(self.trace.wait_thread(RECEIVER));
            }
            if self.reactor.is_some() && !shared.shutdown.stopped() {
                collect(
                    connect(self.address.unwrap()).and_then(|mut client| shutdown_now(&mut client)),
                );
            }
        }
        collect(self.join_reactor());
        // Keep the original receiver observation before terminal cleanup. The
        // fixture calls reactor::run directly, so it owns the same outer join
        // boundary that serve normally executes after its Source view returns.
        if let Some(owner) = self.owner.take() {
            let joined = owner.finish(Ok(()));
            let complete = joined.is_ok();
            collect(joined);
            self.trace.record("runtime_owner_join_returned", |state| {
                state.runtime_join_complete = complete;
            });
        }
        if self.trace.snapshot().owners.contains_key(SHUTDOWN) {
            collect(self.trace.wait_thread(SHUTDOWN));
        }
        if let Some(mut upstream) = self.upstream.take() {
            collect(upstream.finish());
        }
        collect(cleanup_peer());
        // The runtime's actual join boundary has completed before the final
        // shared handle drops. An unused Lua configuration may have no worker;
        // absence is not a thread-exit or join observation.
        self.trace.record("cleanup_drop_shared", |_| {});
        drop(self.shared.take());
        if self.bound {
            collect(require(
                self.trace.snapshot().runtime_join_complete,
                "runtime owner did not complete its actual joins",
            ));
            #[cfg(feature = "lua")]
            if self.trace.snapshot().owners.contains_key(LUA) {
                let exited = self.trace.wait_thread(LUA);
                let complete = exited.is_ok();
                collect(exited);
                self.trace.record(
                    if complete {
                        "lua_started_owner_exited"
                    } else {
                        "lua_started_owner_exit_missing"
                    },
                    |state| {
                        if complete && state.runtime_join_complete {
                            state.lua_cleanup = Some("joined");
                        }
                    },
                );
            } else {
                // This fixture's Source cannot fail before entering its view.
                // A successful runtime join with no Lua entry therefore leaves
                // no started owner; do not manufacture a thread-exit witness.
                let joined = self.trace.snapshot().runtime_join_complete;
                self.trace.record(
                    if joined {
                        "lua_owner_unstarted"
                    } else {
                        "lua_owner_state_unproven"
                    },
                    |state| {
                        if joined {
                            state.lua_cleanup = Some("unstarted");
                        }
                    },
                );
            }
            #[cfg(not(feature = "lua"))]
            self.trace.record("lua_not_compiled", |state| {
                state.lua_cleanup = Some("not_compiled");
            });
            collect(
                self.trace
                    .wait("source Drop witness", |state| state.source_dropped),
            );
            collect(require(
                self.source.upgrade().is_none(),
                "source Weak still upgrades after total cleanup",
            ));
        }
        collect(require(
            self.trace
                .snapshot()
                .owners
                .values()
                .all(|counts| counts.active == 0),
            "an engine view remains active after cleanup",
        ));
        self.trace.record(
            if errors.is_empty() {
                "total_cleanup_complete"
            } else {
                "total_cleanup_failed"
            },
            |_| {},
        );
        eprintln!(
            "F_SHUTDOWN_CLEANUP {}",
            serde_json::to_string(&self.trace.snapshot()).unwrap()
        );
        require(errors.is_empty(), errors.join("; "))
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        let _ = self.cleanup();
    }
}

fn exercise(explicit_stop: bool) -> Observation {
    let mut probe = Probe::default();
    let observed = probe.start().and_then(|()| probe.observe(explicit_stop));
    let cleanup = probe.cleanup();
    // Even the intentionally failing parent assertion below runs only after
    // all real workers, both owned TCP endpoints and the source are released.
    cleanup.expect("F_SHUTDOWN_CLEANUP_FAILED");
    let observed = observed.expect("F_SHUTDOWN_FIXTURE_FAILED");
    eprintln!(
        "F_SHUTDOWN_OBSERVATION {}",
        serde_json::to_string(&observed).unwrap()
    );
    observed
}

#[test]
fn shutdown_now_revokes_receiver_source() {
    let observed = exercise(false);
    assert!(
        observed.receiver_released(),
        "F_SHUTDOWN_RECEIVER_SOURCE_RETAINED: {observed:?}"
    );
}

#[test]
fn explicit_stop_after_shutdown_releases_receiver_source() {
    let observed = exercise(true);
    assert!(
        observed.receiver_released(),
        "F_SHUTDOWN_EXPLICIT_STOP_FAILED: {observed:?}"
    );
}

#[test]
fn shutdown_after_real_connection_refusal_revokes_receiver() {
    let mut probe = Probe::default();
    let observed = (|| -> io::Result<Observation> {
        probe.start_runtime()?;
        // The test owns and closes this listener. The exact OS refusal from the
        // real receiver, not an elapsed delay or a synthetic error, is the gate.
        let unused = TcpListener::bind("127.0.0.1:0")?;
        let refused = unused.local_addr()?;
        drop(unused);
        let mut client = connect(probe.address.unwrap())?;
        let port = refused.port().to_string();
        command(&mut client, &[b"REPLICAOF", b"127.0.0.1", port.as_bytes()])?;
        reply(&mut client, b"+OK\r\n")?;
        probe
            .trace
            .wait("receiver's actual OS ConnectionRefused", |state| {
                state.receive_results.iter().any(|result| {
                    result.kind == "ConnectionRefused" && result.raw_os_error.is_some()
                })
            })?;
        let epoch = probe
            .shared
            .as_ref()
            .unwrap()
            .follower
            .state
            .lock()
            .unwrap()
            .epoch;
        probe.observe_shutdown(client, refused, epoch, false)
    })();
    let cleanup = probe.cleanup();
    cleanup.expect("F_SHUTDOWN_REFUSED_CLEANUP_FAILED");
    let observed = observed.expect("F_SHUTDOWN_REFUSED_FIXTURE_FAILED");
    eprintln!(
        "F_SHUTDOWN_REFUSED_OBSERVATION {}",
        serde_json::to_string(&observed).unwrap()
    );
    assert!(
        observed.receiver_released(),
        "F_SHUTDOWN_REFUSED_RECEIVER_RETAINED: {observed:?}"
    );
}

// Common helper accepts the candidate leaf as an argument; it contains no call
// to a candidate-only method and can still compile with the frozen parent.
pub(super) fn check_receiver_revocation(revoke: impl FnOnce(&super::Follower)) {
    let mut probe = Probe::default();
    let checked = (|| -> io::Result<()> {
        probe.start()?;
        let observed = probe.observe(false)?;
        require(
            observed.follower_active,
            "expected configured replica before leaf",
        )?;
        let shared = probe.shared.as_ref().unwrap();
        let metadata = || {
            let state = shared.follower.state.lock().unwrap();
            (
                state.upstream,
                state.replid.clone(),
                state.offset,
                state.db,
                state.failover,
                state.failover_refused,
            )
        };
        let before = metadata();
        let epoch = shared.follower.state.lock().unwrap().epoch;
        let caller_entries = probe.trace.snapshot().owners["caller"].entered;
        revoke(&shared.follower);
        probe.trace.wait_thread(RECEIVER)?;
        require(
            metadata() == before,
            "receiver revoke changed role/resume metadata",
        )?;
        let state = shared.follower.state.lock().unwrap();
        require(
            state.epoch == epoch.wrapping_add(1),
            "receiver epoch was not revoked",
        )?;
        require(
            !state.connected && state.socket.is_none() && state.client.is_none(),
            "receiver transport still published after revoke",
        )?;
        drop(state);
        require(
            shared.follower.active(),
            "receiver revoke changed the active replica role",
        )?;
        require(
            probe.trace.snapshot().owners["caller"].entered == caller_entries,
            "receiver revoke called into native engine/role handling",
        )?;
        probe
            .trace
            .record("candidate_receiver_revoked_role_preserved", |_| {});
        Ok(())
    })();
    let cleanup = probe.cleanup();
    cleanup.expect("F_SHUTDOWN_REVOKE_CLEANUP_FAILED");
    checked.expect("F_SHUTDOWN_REVOKE_CONTROL_FAILED");
}
