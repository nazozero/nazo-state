use super::*;
use std::cell::Cell;
use std::io::Read;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::AtomicUsize;
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(5);

thread_local! {
    static START_CONTROL: Cell<(bool, usize, usize)> = const { Cell::new((false, 0, 0)) };
}

/// Called only at the cfg(test) thread-start seam, after the prospective
/// channel/context exist. No test state is consulted by a production build.
pub(super) fn before_spawn() -> io::Result<()> {
    START_CONTROL.with(|control| {
        let (armed, failures, attempts) = control.get();
        if !armed {
            return Ok(());
        }
        control.set((true, failures.saturating_sub(1), attempts + 1));
        if failures != 0 {
            Err(io::Error::other("injected worker start failure"))
        } else {
            Ok(())
        }
    })
}

struct StartControl;
impl StartControl {
    fn new(failures: usize) -> Self {
        START_CONTROL.with(|control| {
            assert!(!control.get().0, "nested worker-start fixture");
            control.set((true, failures, 0));
        });
        Self
    }

    fn attempts(&self) -> usize {
        START_CONTROL.with(|control| control.get().2)
    }
}
impl Drop for StartControl {
    fn drop(&mut self) {
        START_CONTROL.with(|control| control.set((false, 0, 0)));
    }
}

#[derive(Default)]
struct Counts {
    entered: AtomicUsize,
    exited: AtomicUsize,
    lua_entered: AtomicUsize,
    lua_exited: AtomicUsize,
    shutdown_entered: AtomicUsize,
    shutdown_exited: AtomicUsize,
    dropped: AtomicUsize,
}

struct CountedSource {
    memory: crate::Memory,
    counts: Arc<Counts>,
}

struct ViewLifetime<'a>(&'a AtomicUsize);
impl Drop for ViewLifetime<'_> {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Release);
    }
}

impl EngineSource for CountedSource {
    type View<'a>
        = crate::Memory
    where
        Self: 'a;

    fn with_engine<'a, R>(&'a self, run: impl FnOnce(&Self::View<'a>) -> R) -> R {
        self.counts.entered.fetch_add(1, Ordering::Release);
        let _lifetime = ViewLifetime(&self.counts.exited);
        let owner = std::thread::current();
        let _owner_lifetime = match owner.name() {
            Some("nazo-lua") => {
                self.counts.lua_entered.fetch_add(1, Ordering::Release);
                Some(ViewLifetime(&self.counts.lua_exited))
            }
            Some("nazo-shutdown") => {
                self.counts.shutdown_entered.fetch_add(1, Ordering::Release);
                Some(ViewLifetime(&self.counts.shutdown_exited))
            }
            _ => None,
        };
        run(&self.memory)
    }
}

impl Drop for CountedSource {
    fn drop(&mut self) {
        self.counts.dropped.fetch_add(1, Ordering::Release);
    }
}

fn new_source() -> (Arc<CountedSource>, Arc<Counts>) {
    let counts = Arc::new(Counts::default());
    let source = Arc::new(CountedSource {
        memory: crate::Memory::default(),
        counts: counts.clone(),
    });
    (source, counts)
}

fn eventually(label: &str, predicate: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !predicate() {
        assert!(Instant::now() < deadline, "{label}");
        std::thread::yield_now();
    }
}

fn connection() -> (Connection, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let reader = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    reader.set_read_timeout(Some(WAIT)).unwrap();
    reader.set_write_timeout(Some(WAIT)).unwrap();
    let mut connection = Connection::new(listener.accept().unwrap().0).unwrap();
    connection.rx = b"*3\r\n$4\r\nEVAL\r\n$9\r\nreturn 13\r\n$1\r\n0\r\n".to_vec();
    connection.buffered = true;
    (connection, reader)
}

fn command_connection(args: &[&[u8]]) -> (Connection, TcpStream) {
    let (mut connection, reader) = connection();
    connection.rx = format!("*{}\r\n", args.len()).into_bytes();
    for arg in args {
        connection
            .rx
            .extend_from_slice(format!("${}\r\n", arg.len()).as_bytes());
        connection.rx.extend_from_slice(arg);
        connection.rx.extend_from_slice(b"\r\n");
    }
    (connection, reader)
}

struct ShutdownDirectory(std::path::PathBuf);

impl ShutdownDirectory {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "nazo-d-shutdown-{}-{}",
            std::process::id(),
            crate::identity::new()
        ));
        // Ownership begins only after create_dir proves this path was absent.
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for ShutdownDirectory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn script_command(waiters: &Waiters, args: &[&[u8]]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut spans = Vec::new();
    for arg in args {
        let start = bytes.len();
        bytes.extend_from_slice(arg);
        spans.push((start, bytes.len()));
    }
    let mut output = Vec::new();
    super::super::script_command(
        &waiters.scripts,
        crate::resp::Args::from_spans(&bytes, &spans),
        &mut output,
    );
    output
}

#[test]
fn default_and_empty_script_administration_leave_owner_resources_uninitialized() {
    let waiters = Waiters::default();
    let executor = &waiters.scripts.executor;
    assert!(!executor.configured());
    assert!(executor.factory.get().is_none());
    assert!(executor.sender.get().is_none());
    assert!(executor.busy.get().is_none());
    assert!(waiters.scripts.lua_config.get().is_none());
    assert_eq!(
        script_command(&waiters, &[b"SCRIPT", b"EXISTS", b"missing"]),
        b"*1\r\n:0\r\n"
    );
    for mode in [b"SYNC".as_slice(), b"ASYNC"] {
        assert_eq!(
            script_command(&waiters, &[b"SCRIPT", b"FLUSH", mode]),
            b"+OK\r\n"
        );
    }
    executor.release(&waiters.clients);
    waiters.scripts.reload_functions();
    assert!(!executor.configured());
    assert!(executor.factory.get().is_none());
    assert!(executor.sender.get().is_none());
    assert!(executor.busy.get().is_none());
    assert!(waiters.scripts.lua_config.get().is_none());
}

#[test]
fn registering_an_unused_source_starts_nothing_and_drop_releases_its_only_lease() {
    let control = StartControl::new(0);
    let (source, counts) = new_source();
    let weak_source = Arc::downgrade(&source);
    let waiters = Arc::new(Waiters::default());
    let weak_waiters = Arc::downgrade(&waiters);
    install(source.clone(), &waiters).unwrap();
    assert!(waiters.scripts.executor.configured());
    assert!(waiters.scripts.executor.sender.get().is_none());
    assert!(waiters.scripts.executor.busy.get().is_none());
    assert!(waiters.scripts.lua_config.get().is_none());
    assert_eq!(Arc::strong_count(&source), 2);
    assert_eq!(Arc::strong_count(&waiters), 1);
    assert_eq!(control.attempts(), 0);
    assert_eq!(counts.entered.load(Ordering::Acquire), 0);
    // Duplicate installation must not replace the original source or retain
    // the rejected source, even though no worker has started yet.
    let (rejected, rejected_counts) = new_source();
    assert!(install(rejected.clone(), &waiters).is_err());
    assert_eq!(Arc::strong_count(&rejected), 1);
    drop(rejected);
    assert_eq!(rejected_counts.dropped.load(Ordering::Acquire), 1);
    drop(source);
    drop(waiters);
    assert!(weak_waiters.upgrade().is_none());
    assert!(weak_source.upgrade().is_none());
    assert_eq!(counts.entered.load(Ordering::Acquire), 0);
    assert_eq!(counts.exited.load(Ordering::Acquire), 0);
    assert_eq!(counts.dropped.load(Ordering::Acquire), 1);
}

#[test]
fn cold_start_failure_returns_resources_then_same_registration_retries_once() {
    let control = StartControl::new(1);
    let (source, counts) = new_source();
    let waiters = Arc::new(Waiters::default());
    let weak_waiters = Arc::downgrade(&waiters);
    install(source.clone(), &waiters).unwrap();
    let executor = &waiters.scripts.executor;
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let wake = delivery.notifier().unwrap();
    let completed = Arc::<Completions>::default();
    let waiting = crate::client::Record::new(15806);
    waiters.clients.register(&waiting);
    waiting.wait(&wake, 99);
    let mut pause = waiters.clients.wait_for_worker(executor.busy().clone());
    let (peer, mut reader) = connection();
    assert!(executor.claim());
    assert!(!pause.poll());
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    let error = executor
        .dispatch(
            &waiters.clients,
            peer,
            Some(Permit::acquire(&waiters).unwrap()),
            7,
            completed.clone(),
            wake.clone(),
        )
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Other);
    assert_eq!(error.to_string(), "injected worker start failure");
    assert_eq!(control.attempts(), 1);
    assert!(executor.sender.get().is_none());
    assert!(executor.factory.get().unwrap().lock().unwrap().is_some());
    assert!(!executor.busy().load(Ordering::Acquire));
    assert!(pause.poll());
    assert!(delivery.take_ready().unwrap().contains(&99));
    assert_eq!(reader.read(&mut [0]).unwrap(), 0);
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    assert!(completed.take().is_empty());
    assert_eq!(Arc::strong_count(&source), 2);
    assert_eq!(counts.entered.load(Ordering::Acquire), 0);

    for slot in [8, 9] {
        let (peer, mut reader) = connection();
        assert!(executor.claim());
        executor
            .dispatch(
                &waiters.clients,
                peer,
                Some(Permit::acquire(&waiters).unwrap()),
                slot,
                completed.clone(),
                wake.clone(),
            )
            .unwrap();
        let mut reply = [0; 5];
        reader.read_exact(&mut reply).unwrap();
        assert_eq!(&reply, b":13\r\n");
        eventually("worker did not release its successful claim", || {
            !executor.busy().load(Ordering::Acquire)
        });
        let mut finished = completed.take();
        assert_eq!(finished.len(), 1);
        let finished = finished.pop().unwrap();
        assert_eq!(finished.slot, slot);
        assert!(matches!(&finished.result, Ok(true)));
        assert!(!finished.connection.script_worker);
        assert!(!finished.connection.script_offload);
        assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 1);
        assert!(executor.factory.get().unwrap().lock().unwrap().is_none());
        assert!(executor.sender.get().is_some());
        assert!(waiters.scripts.lua_config.get().is_some());
        assert_eq!(
            control.attempts(),
            2,
            "a hot dispatch must not start another worker"
        );
        assert_eq!(counts.entered.load(Ordering::Acquire), 1);
        assert_eq!(
            Arc::strong_count(&source),
            2,
            "the factory retained a source after successful start"
        );
        drop(finished);
        assert_eq!(reader.read(&mut [0]).unwrap(), 0);
        assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    }
    drop(pause);
    drop(delivery);
    drop(waiters);
    eventually(
        "unused worker/source did not terminate after owner drop",
        || counts.exited.load(Ordering::Acquire) == 1 && Arc::strong_count(&source) == 1,
    );
    assert!(weak_waiters.upgrade().is_none());
    drop(source);
    assert_eq!(counts.dropped.load(Ordering::Acquire), 1);
}

#[test]
fn stopped_lifecycle_rejects_first_dispatch_without_starting_a_worker() {
    let control = StartControl::new(0);
    let (source, counts) = new_source();
    let waiters = Arc::new(Waiters::default());
    let weak_waiters = Arc::downgrade(&waiters);
    install(source.clone(), &waiters).unwrap();
    crate::shutdown::bind(&source, &waiters).unwrap();
    let executor = &waiters.scripts.executor;
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let wake = delivery.notifier().unwrap();
    let completed = Arc::<Completions>::default();

    // Stop between the real owner's offload decision and its dispatch. This
    // is an existing reactor handoff boundary, not a fabricated busy flag.
    let (mut peer, mut reader) = connection();
    let record = peer.session.record.clone();
    waiters.clients.register(&record);
    let permit = Permit::acquire(&waiters).unwrap();
    assert!(
        peer.step_with_session(&source.memory, 0, false, &mut delivery, 7)
            .unwrap()
    );
    assert!(peer.script_offload);
    assert!(executor.busy().load(Ordering::Acquire));
    assert!(!waiters.clients.script_active());
    assert!(waiters.clients.script_busy_message().is_none());
    assert!(executor.sender.get().is_none());
    assert_eq!(control.attempts(), 0);
    assert_eq!(counts.entered.load(Ordering::Acquire), 0);

    // Use the actual SHUTDOWN command and bound native EngineSource. The
    // lifecycle thread's View is counted separately from a Lua worker View.
    let (mut stopping, stopping_reader) = connection();
    stopping.rx = b"*2\r\n$8\r\nSHUTDOWN\r\n$3\r\nNOW\r\n".to_vec();
    waiters.clients.register(&stopping.session.record);
    let stopping_permit = Permit::acquire(&waiters).unwrap();
    stopping
        .step_with_session(&source.memory, 0, false, &mut delivery, 8)
        .unwrap();
    eventually(
        "the real shutdown did not complete before first dispatch",
        || {
            waiters.shutdown.stopped()
                && record.closed.load(Ordering::Acquire)
                && counts.shutdown_exited.load(Ordering::Acquire) == 1
                && counts.exited.load(Ordering::Acquire) == 1
                && Arc::strong_count(&source) == 2
        },
    );
    assert_eq!(counts.shutdown_entered.load(Ordering::Acquire), 1);
    assert_eq!(counts.lua_entered.load(Ordering::Acquire), 0);
    assert_eq!(counts.lua_exited.load(Ordering::Acquire), 0);
    assert_eq!(counts.entered.load(Ordering::Acquire), 1);
    assert!(executor.busy().load(Ordering::Acquire));
    drop(stopping);
    drop(stopping_permit);
    drop(stopping_reader);
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 1);
    let mut pause = waiters.clients.wait_for_worker(executor.busy().clone());
    assert!(!pause.poll());

    let dispatched = executor.dispatch(
        &waiters.clients,
        peer,
        Some(permit),
        7,
        completed.clone(),
        wake,
    );
    // The negative control removes only the cold fence's STOPPED check. Its
    // exact failure must be this assertion, not a timeout or an arbitrary panic.
    assert!(
        dispatched.is_err(),
        "D_LUA_STOPPED_COLD_START_FENCE: a stopped runtime accepted its first dispatch"
    );
    assert_eq!(dispatched.unwrap_err().kind(), io::ErrorKind::NotConnected);
    assert_eq!(control.attempts(), 0);
    assert!(executor.sender.get().is_none());
    assert!(executor.factory.get().unwrap().lock().unwrap().is_some());
    assert!(!executor.busy().load(Ordering::Acquire));
    assert!(pause.poll());
    assert!(completed.take().is_empty());
    assert_eq!(reader.read(&mut [0]).unwrap(), 0);
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);
    assert!(waiters.scripts.lua_config.get().is_none());
    assert_eq!(counts.lua_entered.load(Ordering::Acquire), 0);
    assert_eq!(counts.lua_exited.load(Ordering::Acquire), 0);
    assert_eq!(Arc::strong_count(&source), 2);

    drop(pause);
    drop(delivery);
    drop(waiters);
    eventually("stopped owner retained its source or Waiters lease", || {
        weak_waiters.upgrade().is_none() && Arc::strong_count(&source) == 1
    });
    drop(source);
    assert_eq!(counts.dropped.load(Ordering::Acquire), 1);
    println!(
        "on-demand-stopped-observation {}",
        serde_json::json!({
            "actual_step_claimed": true,
            "shutdown_stopped_before_dispatch": true,
            "closed_record_before_dispatch": true,
            "dispatch_rejected": true,
            "spawn_attempts": control.attempts(),
            "lua_views_entered": counts.lua_entered.load(Ordering::Acquire),
            "lua_views_exited": counts.lua_exited.load(Ordering::Acquire),
            "shutdown_views_entered": counts.shutdown_entered.load(Ordering::Acquire),
            "shutdown_views_exited": counts.shutdown_exited.load(Ordering::Acquire),
            "socket_eof": true,
            "permit_returned": true,
            "busy_released": true,
            "sender_uninitialized": true,
            "completion_empty": true,
            "source_dropped": counts.dropped.load(Ordering::Acquire),
            "waiters_released": weak_waiters.upgrade().is_none()
        })
    );
}

#[test]
fn failed_shutdown_save_restores_admission_for_the_first_lua_dispatch() {
    let control = StartControl::new(0);
    let directory = ShutdownDirectory::new();
    let blocked = directory.0.join("blocked.rdb");
    std::fs::create_dir(&blocked).unwrap();
    std::fs::write(blocked.join("owned-marker"), b"keep").unwrap();
    let (source, counts) = new_source();
    let waiters = Arc::new(Waiters::default());
    let weak_waiters = Arc::downgrade(&waiters);
    install(source.clone(), &waiters).unwrap();
    crate::shutdown::bind(&source, &waiters).unwrap();
    let executor = &waiters.scripts.executor;
    let mut delivery = Delivery::new(&waiters.channels, &waiters);
    let wake = delivery.notifier().unwrap();
    let completed = Arc::<Completions>::default();

    // CONFIG accepts a real existing directory and a valid base filename.
    // AtomicFile::publish must then fail to rename its regular snapshot over
    // our nonempty directory, including when the test process runs as root.
    let (mut configuring, mut config_reader) = command_connection(&[
        b"CONFIG",
        b"SET",
        b"dir",
        directory.0.to_str().unwrap().as_bytes(),
        b"dbfilename",
        b"blocked.rdb",
    ]);
    waiters.clients.register(&configuring.session.record);
    let config_permit = Permit::acquire(&waiters).unwrap();
    assert!(
        configuring
            .step_with_session(&source.memory, 0, false, &mut delivery, 6)
            .unwrap()
    );
    let mut configured = [0; 5];
    config_reader.read_exact(&mut configured).unwrap();
    assert_eq!(&configured, b"+OK\r\n");
    assert_eq!(
        waiters.persistence.options().directory,
        std::fs::canonicalize(&directory.0).unwrap()
    );
    assert_eq!(waiters.persistence.options().filename, "blocked.rdb");
    drop(configuring);
    drop(config_permit);
    drop(config_reader);

    let (mut stopping, mut stopping_reader) = command_connection(&[b"SHUTDOWN", b"SAVE", b"NOW"]);
    waiters.clients.register(&stopping.session.record);
    let stopping_permit = Permit::acquire(&waiters).unwrap();
    stopping
        .step_with_session(&source.memory, 0, false, &mut delivery, 7)
        .unwrap();
    eventually(
        "the real failing shutdown did not release its native View",
        || {
            counts.shutdown_exited.load(Ordering::Acquire) == 1
                && counts.exited.load(Ordering::Acquire) == 1
                && Arc::strong_count(&source) == 2
        },
    );
    assert_eq!(counts.shutdown_entered.load(Ordering::Acquire), 1);
    assert_eq!(counts.lua_entered.load(Ordering::Acquire), 0);
    assert!(!waiters.shutdown.stopped());
    assert!(!stopping.session.record.closed.load(Ordering::Acquire));
    assert!(
        stopping
            .step_with_session(&source.memory, 0, false, &mut delivery, 7)
            .unwrap()
    );
    let expected_error = b"-ERR Errors trying to SHUTDOWN. Check logs.\r\n";
    let mut error_reply = vec![0; expected_error.len()];
    stopping_reader.read_exact(&mut error_reply).unwrap();
    assert_eq!(error_reply.as_slice(), expected_error.as_slice());
    assert!(stopping.session.wait.is_none());
    assert!(blocked.is_dir());
    assert_eq!(
        std::fs::read(blocked.join("owned-marker"))
            .unwrap()
            .as_slice(),
        b"keep".as_slice()
    );
    let files: Vec<_> = std::fs::read_dir(&directory.0)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(files, vec![std::ffi::OsString::from("blocked.rdb")]);
    assert!(executor.sender.get().is_none());
    assert!(waiters.scripts.lua_config.get().is_none());
    assert_eq!(control.attempts(), 0);
    drop(stopping);
    drop(stopping_permit);
    drop(stopping_reader);
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);

    // The same registered source must now accept its first real Lua command.
    let (mut peer, mut reader) = connection();
    waiters.clients.register(&peer.session.record);
    let permit = Permit::acquire(&waiters).unwrap();
    assert!(
        peer.step_with_session(&source.memory, 0, false, &mut delivery, 8)
            .unwrap()
    );
    assert!(peer.script_offload);
    executor
        .dispatch(
            &waiters.clients,
            peer,
            Some(permit),
            8,
            completed.clone(),
            wake,
        )
        .unwrap();
    let mut reply = [0; 5];
    reader.read_exact(&mut reply).unwrap();
    assert_eq!(&reply, b":13\r\n");
    eventually("recovered Lua dispatch did not release busy", || {
        !executor.busy().load(Ordering::Acquire)
    });
    let mut finished = completed.take();
    assert_eq!(finished.len(), 1);
    let finished = finished.pop().unwrap();
    assert_eq!(finished.slot, 8);
    assert!(matches!(&finished.result, Ok(true)));
    assert!(!finished.connection.script_worker);
    assert!(!finished.connection.script_offload);
    assert!(executor.sender.get().is_some());
    assert!(executor.factory.get().unwrap().lock().unwrap().is_none());
    assert!(waiters.scripts.lua_config.get().is_some());
    assert!(!waiters.shutdown.stopped());
    assert_eq!(control.attempts(), 1);
    assert_eq!(counts.lua_entered.load(Ordering::Acquire), 1);
    assert_eq!(counts.entered.load(Ordering::Acquire), 2);
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 1);
    drop(finished);
    assert_eq!(reader.read(&mut [0]).unwrap(), 0);
    assert_eq!(waiters.clients.active.load(Ordering::Relaxed), 0);

    drop(delivery);
    drop(waiters);
    eventually(
        "recovered worker retained its source or Waiters lease",
        || {
            counts.lua_exited.load(Ordering::Acquire) == 1
                && Arc::strong_count(&source) == 1
                && weak_waiters.upgrade().is_none()
        },
    );
    drop(source);
    assert_eq!(counts.dropped.load(Ordering::Acquire), 1);
    println!(
        "on-demand-shutdown-failure-observation {}",
        serde_json::json!({
            "config_accepted": true,
            "failure_reply_verified": true,
            "save_target_remained_directory": true,
            "temporary_file_removed": true,
            "shutdown_stopped": false,
            "shutdown_views_entered": counts.shutdown_entered.load(Ordering::Acquire),
            "shutdown_views_exited": counts.shutdown_exited.load(Ordering::Acquire),
            "lua_views_entered": counts.lua_entered.load(Ordering::Acquire),
            "lua_views_exited": counts.lua_exited.load(Ordering::Acquire),
            "spawn_attempts": control.attempts(),
            "lua_reply_verified": true,
            "socket_eof": true,
            "permit_returned": true,
            "busy_released": true,
            "source_dropped": counts.dropped.load(Ordering::Acquire),
            "waiters_released": weak_waiters.upgrade().is_none()
        })
    );
}
