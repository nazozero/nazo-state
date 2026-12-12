//! Exercise the actual standalone entry points, then reopen Native exactly once.
//! Each case uses a fresh test process because capability options are OnceLocks.
use crate::{
    engine::{Engine, EngineSource, Persisted},
    resp,
};
use std::{
    any::Any,
    cell::RefCell,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

const WAIT: Duration = Duration::from_secs(10);
thread_local! {
    // An actual Native lease survives a completed snapshot until this real
    // worker's TLS is destroyed. Counter drain cannot satisfy this oracle.
    static SNAPSHOT_LEASE: RefCell<Option<Box<dyn Any>>> = const { RefCell::new(None) };
}

struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("nazo-a-runtime-owner-{}", crate::identity::new()));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Signal {
    value: Mutex<bool>,
    changed: Condvar,
}
impl Signal {
    fn is_set(&self) -> bool {
        *self.value.lock().unwrap()
    }

    fn set(&self) {
        *self.value.lock().unwrap() = true;
        self.changed.notify_all();
    }
    fn wait(&self) {
        let ready = self.value.lock().unwrap();
        let (ready, _) = self
            .changed
            .wait_timeout_while(ready, WAIT, |ready| !*ready)
            .unwrap();
        assert!(*ready, "real worker did not reach its source entry");
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Failure {
    None,
    #[cfg(feature = "lua")]
    Bind,
    #[cfg(feature = "lua")]
    LuaEntry,
    SingleView,
    SecondIo,
}
struct Source<const SYNC: bool> {
    native: Arc<Persisted<SYNC>>,
    failure: Failure,
    entries: AtomicUsize,
    failure_reached: Arc<AtomicBool>,
    lua: Arc<Signal>,
    snapshot: Arc<Signal>,
}
impl<const SYNC: bool> EngineSource for Source<SYNC> {
    type View<'a> = <Persisted<SYNC> as EngineSource>::View<'a>;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        let current = thread::current();
        let name = current.name().unwrap_or("");
        if name == "nazo-lua" {
            self.lua.set();
            #[cfg(feature = "lua")]
            if self.failure == Failure::LuaEntry {
                self.failure_reached.store(true, Ordering::Release);
                panic!("intentional first Lua source failure");
            }
        } else if name == "nazo-snapshot" {
            SNAPSHOT_LEASE.with(|lease| {
                *lease.borrow_mut() = Some(Box::new(self.native.clone()));
            });
            self.snapshot.set();
        } else if name == "nazo-io-1" && self.failure == Failure::SecondIo {
            panic!("intentional second I/O source failure");
        } else if !name.starts_with("nazo-") {
            let entry = self.entries.fetch_add(1, Ordering::SeqCst) + 1;
            #[cfg(feature = "lua")]
            if self.failure == Failure::Bind && entry == 2 {
                // Persistence recovery follows Lua configuration, but no Lua
                // activation has happened during this failed binding.
                self.failure_reached.store(true, Ordering::Release);
                panic!("intentional bind failure before Lua activation");
            }
            if self.failure == Failure::SingleView && entry == 3 {
                self.failure_reached.store(true, Ordering::Release);
                panic!("intentional single-reactor source failure");
            }
        }
        self.native.with_engine(run)
    }
}

fn source<const SYNC: bool>(path: &Path, failure: Failure) -> Source<SYNC> {
    Source {
        native: Arc::new(Persisted::open(path.to_owned(), 2, false).unwrap()),
        failure,
        entries: AtomicUsize::new(0),
        failure_reached: Arc::default(),
        lua: Arc::default(),
        snapshot: Arc::default(),
    }
}

fn isolated(name: &str, run: impl FnOnce()) {
    const KEY: &str = "NAZO_A_RUNTIME_OWNER_CASE";
    if std::env::var(KEY).as_deref() == Ok(name) {
        run();
        return;
    }
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("runtime::tests::{name}"), "--nocapture"])
        .env(KEY, name)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{name}: {:?}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

fn send(socket: &mut TcpStream, args: &[&[u8]]) {
    let mut request = Vec::new();
    request.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', args.len() as i64));
    for argument in args {
        resp::bulk(&mut request, Some(argument));
    }
    socket.write_all(&request).unwrap();
}
fn line(peer: &mut BufReader<TcpStream>, args: &[&[u8]]) -> Vec<u8> {
    send(peer.get_mut(), args);
    let mut response = Vec::new();
    peer.read_until(b'\n', &mut response).unwrap();
    response
}
fn peer(address: std::net::SocketAddr) -> BufReader<TcpStream> {
    let stream = TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(WAIT)).unwrap();
    stream.set_write_timeout(Some(WAIT)).unwrap();
    BufReader::new(stream)
}
fn expect_close(peer: &mut BufReader<TcpStream>) {
    match peer.read(&mut [0]) {
        Ok(0) => {}
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::ConnectionReset | io::ErrorKind::UnexpectedEof
            ) => {}
        result => panic!("shutdown did not close its real TCP peer: {result:?}"),
    }
}
fn first_reopen<const SYNC: bool>(path: &Path, expected: bool) {
    // Deliberately no polling, sleep, retry or dropping an extra Source owner.
    let reopened = Persisted::<SYNC>::open(path.to_owned(), 2, false)
        .expect("serve returned before all Native owners had been released");
    if expected {
        reopened.with_engine(|db| {
            db.get(b"runtime:ack", |value| {
                assert_eq!(
                    nazo_state::native::decode_string(value.unwrap()).unwrap(),
                    b"preserved"
                );
            })
            .unwrap();
        });
    }
}

fn shutdown_case<const SYNC: bool>(multi: bool) {
    let directory = Directory::new();
    let path = directory.0.join("native");
    let source = source::<SYNC>(&path, Failure::None);
    let snapshot = source.snapshot.clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let worker = thread::Builder::new()
        .name("a-runtime-server".into())
        .spawn(move || {
            if multi {
                crate::admission::serve(listener, source, 2)
            } else {
                crate::reactor::serve(listener, source, 2)
            }
        })
        .unwrap();
    let mut peer = peer(address);
    assert_eq!(line(&mut peer, &[b"PING"]), b"+PONG\r\n");
    assert_eq!(
        line(
            &mut peer,
            &[
                b"CONFIG",
                b"SET",
                b"dir",
                directory.0.to_str().unwrap().as_bytes()
            ]
        ),
        b"+OK\r\n"
    );
    assert_eq!(
        line(&mut peer, &[b"SET", b"runtime:ack", b"preserved"]),
        b"+OK\r\n"
    );
    assert_eq!(
        line(&mut peer, &[b"BGSAVE"]),
        b"+Background saving started\r\n"
    );
    snapshot.wait();
    send(peer.get_mut(), &[b"SHUTDOWN", b"NOSAVE", b"NOW"]);
    expect_close(&mut peer);
    worker.join().unwrap().unwrap();
    first_reopen::<SYNC>(&path, true);
}

#[test]
fn single_write_shutdown_joins_snapshot_tls_and_reopens_native_on_first_attempt() {
    isolated(
        "single_write_shutdown_joins_snapshot_tls_and_reopens_native_on_first_attempt",
        || shutdown_case::<false>(false),
    );
}

#[test]
fn multiple_sync_owners_shutdown_and_reopen_native_on_first_attempt() {
    isolated(
        "multiple_sync_owners_shutdown_and_reopen_native_on_first_attempt",
        || {
            assert!(thread::available_parallelism().unwrap().get() >= 2);
            shutdown_case::<true>(true);
        },
    );
}

#[cfg(feature = "lua")]
#[test]
fn binding_unwind_before_lua_activation_releases_native_on_first_attempt() {
    isolated(
        "binding_unwind_before_lua_activation_releases_native_on_first_attempt",
        || {
            let directory = Directory::new();
            let path = directory.0.join("native");
            let source = source::<true>(&path, Failure::Bind);
            let lua = source.lua.clone();
            let failure_reached = source.failure_reached.clone();
            let worker = thread::Builder::new()
                .name("a-runtime-bind-failure".into())
                .spawn(move || {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        super::bind(
                            source,
                            "127.0.0.1:0".parse().unwrap(),
                            nazo_state::pubsub::PubSub::default(),
                        )
                    }))
                    .is_err_and(|payload| {
                        payload.downcast_ref::<&str>().is_some_and(|message| {
                            *message == "intentional bind failure before Lua activation"
                        })
                    })
                })
                .unwrap();
            assert!(worker.join().unwrap());
            assert!(failure_reached.load(Ordering::Acquire));
            assert!(!lua.is_set(), "failed binding activated a Lua worker");
            first_reopen::<true>(&path, false);
        },
    );
}

#[cfg(feature = "lua")]
#[test]
fn first_lua_source_unwind_is_joined_before_native_reopen() {
    isolated(
        "first_lua_source_unwind_is_joined_before_native_reopen",
        || {
            let directory = Directory::new();
            let path = directory.0.join("native");
            let source = source::<true>(&path, Failure::LuaEntry);
            let lua = source.lua.clone();
            let failure_reached = source.failure_reached.clone();
            let worker = thread::Builder::new()
                .name("a-runtime-lua-entry-failure".into())
                .spawn(move || {
                    let (db, waiters) = super::bind(
                        source,
                        "127.0.0.1:0".parse().unwrap(),
                        nazo_state::pubsub::PubSub::default(),
                    )
                    .unwrap();
                    let owner = super::Owner::new(waiters.clone());
                    assert!(!lua.is_set(), "binding activated Lua before first use");
                    crate::script::work::ensure(&db, &waiters).unwrap();
                    // This is the actual worker's Source entry, after startup
                    // readiness. A timeout cannot satisfy the join-error oracle.
                    lua.wait();
                    owner.finish(Ok(()))
                })
                .unwrap();
            let error = worker.join().unwrap().unwrap_err();
            assert!(failure_reached.load(Ordering::Acquire));
            assert!(
                error.to_string().contains("Lua join"),
                "unexpected runtime cleanup failure: {error}"
            );
            first_reopen::<true>(&path, false);
        },
    );
}

#[test]
fn single_view_unwind_releases_all_runtime_owners_before_native_reopen() {
    isolated(
        "single_view_unwind_releases_all_runtime_owners_before_native_reopen",
        || {
            let directory = Directory::new();
            let path = directory.0.join("native");
            let source = source::<false>(&path, Failure::SingleView);
            let lua = source.lua.clone();
            let failure_reached = source.failure_reached.clone();
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let worker = thread::Builder::new()
                .name("a-runtime-single-failure".into())
                .spawn(move || {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        crate::reactor::serve(listener, source, 2)
                    }))
                    .is_err_and(|payload| {
                        payload.downcast_ref::<&str>().is_some_and(|message| {
                            *message == "intentional single-reactor source failure"
                        })
                    })
                })
                .unwrap();
            assert!(worker.join().unwrap());
            assert!(failure_reached.load(Ordering::Acquire));
            assert!(!lua.is_set(), "failed first view activated a Lua worker");
            first_reopen::<false>(&path, false);
        },
    );
}

#[test]
fn second_io_startup_failure_stops_existing_owner_before_native_reopen() {
    isolated(
        "second_io_startup_failure_stops_existing_owner_before_native_reopen",
        || {
            assert!(thread::available_parallelism().unwrap().get() >= 2);
            let directory = Directory::new();
            let path = directory.0.join("native");
            let source = source::<true>(&path, Failure::SecondIo);
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let worker = thread::Builder::new()
                .name("a-runtime-multi-failure".into())
                .spawn(move || crate::admission::serve(listener, source, 2))
                .unwrap();
            assert!(worker.join().unwrap().is_err());
            first_reopen::<true>(&path, false);
        },
    );
}

#[cfg(target_os = "linux")]
#[test]
fn listener_failure_cancels_sources_and_releases_native_before_return() {
    isolated(
        "listener_failure_cancels_sources_and_releases_native_before_return",
        || {
            use std::os::fd::AsRawFd;
            let directory = Directory::new();
            let path = directory.0.join("native");
            let source = source::<false>(&path, Failure::None);
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let address = listener.local_addr().unwrap();
            let control = listener.try_clone().unwrap();
            let worker = thread::Builder::new()
                .name("a-runtime-listener-failure".into())
                .spawn(move || crate::reactor::serve(listener, source, 2))
                .unwrap();
            let mut peer = peer(address);
            assert_eq!(line(&mut peer, &[b"PING"]), b"+PONG\r\n");
            // The same real Linux listener cancellation used by StopAccept,
            // now without setting the successful SHUTDOWN flag.
            assert_eq!(
                unsafe { libc::shutdown(control.as_raw_fd(), libc::SHUT_RD) },
                0
            );
            assert!(worker.join().unwrap().is_err());
            expect_close(&mut peer);
            first_reopen::<false>(&path, false);
        },
    );
}
