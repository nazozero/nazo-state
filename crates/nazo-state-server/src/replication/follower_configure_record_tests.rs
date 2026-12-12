//! Common controls for the normal-configure unwind before terminal cancellation.
//! Each control owns a real Delivery wait, a live Session and transport clones.
use super::Follower;
use crate::session::{Delivery, Session, Waiters, Wake};
use std::{
    io::{self, Read},
    net::{Shutdown, TcpListener, TcpStream},
    panic::{AssertUnwindSafe, catch_unwind},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, atomic::Ordering, mpsc},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const CHILD: &str = "NAZO_STATE_CONFIGURE_RECORD_ORACLE_CHILD";
const SCHEDULE: &str = "CONFIGURE_RECORD_RETENTION_ORACLE schedule=poisoned_configure";
const NEGATIVE: &str =
    "CONFIGURE_RECORD_RETENTION_ORACLE negative=record_lost_before_terminal_wake";
const COMPLETE: &str = "CONFIGURE_RECORD_RETENTION_ORACLE completed";
const GUARD: Duration = Duration::from_secs(2);
const SLOT: usize = 43;

#[derive(Clone, Copy, Debug)]
enum Case {
    Notification,
    Slots,
}

struct ChildProcess(Option<Child>);
impl Drop for ChildProcess {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn bounded(name: &str, case: Case) {
    let module = module_path!().split_once("::").unwrap().1;
    let name = format!("{module}::{name}");
    if std::env::var(CHILD).is_ok_and(|value| value == name) {
        check(case);
        return;
    }
    let child = Command::new(std::env::current_exe().unwrap())
        .args([name.as_str(), "--exact", "--nocapture", "--test-threads=1"])
        .env(CHILD, &name)
        // Controlled poison panics are expected. Keep their pipe output small.
        .env("RUST_BACKTRACE", "0")
        .env("RUST_LIB_BACKTRACE", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut cleanup = ChildProcess(Some(child));
    let child = cleanup.0.as_mut().unwrap();
    let deadline = Instant::now() + Duration::from_secs(20);
    let timed_out = loop {
        if child.try_wait().unwrap().is_some() {
            break false;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            break true;
        }
        // Only an outer failure bound, never a scheduling/performance oracle.
        thread::park_timeout(Duration::from_millis(5));
    };
    let output = cleanup.0.take().unwrap().wait_with_output().unwrap();
    let log = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    eprintln!(
        "CONFIGURE_RECORD_RETENTION_ORACLE child_timed_out={timed_out} status={}\n{log}",
        output.status,
    );
    assert!(
        !timed_out,
        "configure-record child exceeded its safety deadline"
    );
    assert!(log.contains(SCHEDULE), "normal configure was not reached");
    assert!(output.status.success(), "configure-record child failed");
    assert!(
        log.contains(COMPLETE),
        "configure-record receipt is missing"
    );
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WaitExit {
    Ready,
    Io(io::ErrorKind),
    Panicked,
    Cancelled,
}

struct WaitingWorker {
    handle: Option<JoinHandle<WaitExit>>,
    wake: Option<Arc<Wake>>,
    start: Option<mpsc::Sender<()>>,
    entered: mpsc::Receiver<()>,
    done: mpsc::Receiver<WaitExit>,
    initially_empty: bool,
}

impl WaitingWorker {
    fn new() -> Self {
        let (setup_send, setup) = mpsc::channel();
        let (start, start_receive) = mpsc::channel();
        let (entered_send, entered) = mpsc::channel();
        let (done_send, done) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("configure-record-wait".into())
            .spawn(move || {
                let broker = nazo_state::pubsub::PubSub::default();
                let shared = Waiters::default();
                let mut delivery = Delivery::new(&broker, &shared);
                let wake = delivery.notifier().unwrap();
                let empty = delivery.take_ready().unwrap().is_empty();
                if setup_send.send((wake, empty)).is_err() || start_receive.recv().is_err() {
                    return WaitExit::Cancelled;
                }
                let _ = entered_send.send(());
                // Real production wait with no deadline. Slots poison remains
                // an ordinary-business panic after the notification is read.
                let result = match catch_unwind(AssertUnwindSafe(|| delivery.wait_in_process(None)))
                {
                    Ok(Ok(())) => WaitExit::Ready,
                    Ok(Err(error)) => WaitExit::Io(error.kind()),
                    Err(_) => WaitExit::Panicked,
                };
                let _ = done_send.send(result);
                result
            })
            .unwrap();
        let mut worker = Self {
            handle: Some(handle),
            wake: None,
            start: Some(start),
            entered,
            done,
            initially_empty: false,
        };
        let (wake, empty) = setup.recv_timeout(GUARD).unwrap();
        worker.wake = Some(wake);
        worker.initially_empty = empty;
        worker
    }

    fn start(&mut self) {
        self.start.take().unwrap().send(()).unwrap();
        self.entered.recv_timeout(GUARD).unwrap();
    }

    fn finish(&mut self) -> Option<thread::Result<WaitExit>> {
        self.handle.as_ref()?;
        // A fixture failure before start closes the start channel. A failure
        // after start explicitly notifies before native join. The child guard
        // bounds even an unexpected failure of this last-resort cleanup path.
        drop(self.start.take());
        if let Some(wake) = self.wake.as_ref() {
            wake.ready_terminal(SLOT);
        }
        self.handle.take().map(JoinHandle::join)
    }
}

impl Drop for WaitingWorker {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

fn poison<T>(lock: &Mutex<T>) {
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _guard = lock.lock().unwrap();
            panic!("test-only notification poison before normal configure");
        }))
        .is_err()
    );
    assert!(lock.is_poisoned());
}

fn check(case: Case) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let transport = TcpStream::connect(address).unwrap();
    let (mut peer, _) = listener.accept().unwrap();
    peer.set_read_timeout(Some(GUARD)).unwrap();
    let follower = Follower::default();
    // Session and the original/Record transport clones remain alive through
    // assertions, so Session Drop or dropping State.socket cannot fake success.
    let session = Session::default();
    let client = session.record.clone();
    client.socket(&transport).unwrap();
    let mut worker = WaitingWorker::new();
    let wake = worker.wake.as_ref().unwrap().clone();
    client.bind_notification(&wake, SLOT);
    assert!(!client.closed.load(Ordering::Acquire));
    {
        let mut state = follower.state.lock().unwrap();
        state.epoch = 17;
        state.upstream = Some(address);
        state.replid = "a".repeat(40);
        state.offset = 123;
        state.db = 2;
        state.connected = true;
        state.client = Some(client.clone());
        state.socket = Some(transport.try_clone().unwrap());
    }
    follower.active.store(true, Ordering::Release);
    assert!(!follower.apply.is_poisoned() && !follower.state.is_poisoned());
    worker.start();
    let waiting_before_configure = matches!(worker.done.try_recv(), Err(mpsc::TryRecvError::Empty));
    match case {
        Case::Notification => poison(client.notification_lock_for_test()),
        Case::Slots => poison(wake.slots_lock_for_test()),
    }
    // Only this normal business call poisons apply/state. It must still panic.
    let configured = catch_unwind(AssertUnwindSafe(|| follower.configure(None)));
    let retained = {
        let state = follower.state.lock().unwrap_or_else(|p| p.into_inner());
        state
            .client
            .as_ref()
            .is_some_and(|record| Arc::ptr_eq(record, &client))
    };
    eprintln!("{SCHEDULE} case={case:?}");
    let revoked = catch_unwind(AssertUnwindSafe(|| follower.revoke_receiver()));
    let closed_before_cleanup = client.closed.load(Ordering::Acquire);
    let completed_before_cleanup = worker.done.recv_timeout(GUARD);
    let peer_result = peer.read(&mut [0; 1]);
    let slots_before_cleanup = wake
        .slots_lock_for_test()
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let metadata = {
        let state = follower.state.lock().unwrap_or_else(|p| p.into_inner());
        (
            state.epoch,
            state.upstream,
            state.replid.clone(),
            state.offset,
            state.db,
            state.connected,
            state.client.is_none(),
            state.socket.is_none(),
        )
    };
    // Freeze every observation before the explicit rescue wake. In the common
    // parent this releases the missing-notification wait, then really joins it.
    let joined = worker.finish().unwrap();
    let _ = transport.shutdown(Shutdown::Both);
    let expected = match case {
        Case::Notification => WaitExit::Ready,
        Case::Slots => WaitExit::Panicked,
    };
    assert!(worker.initially_empty && waiting_before_configure);
    assert!(
        configured.is_err(),
        "normal configure must preserve poison semantics"
    );
    assert!(follower.apply.is_poisoned() && follower.state.is_poisoned());
    assert!(client.notification_lock_for_test().is_poisoned());
    assert_eq!(
        wake.slots_lock_for_test().is_poisoned(),
        matches!(case, Case::Slots)
    );
    assert!(
        revoked.is_ok(),
        "terminal revoke must recover only terminal guards"
    );
    assert!(closed_before_cleanup);
    assert_eq!(
        peer_result.unwrap(),
        0,
        "terminal revoke did not produce TCP EOF"
    );
    let joined = joined.unwrap();
    assert_eq!(joined, expected, "controlled wait did not actually join");
    assert_eq!(
        metadata,
        (18, Some(address), "a".repeat(40), 123, 2, false, true, true)
    );
    assert!(follower.active());
    assert!(catch_unwind(AssertUnwindSafe(|| follower.configure(None))).is_err());
    assert!(catch_unwind(AssertUnwindSafe(|| client.wake())).is_err());
    if matches!(case, Case::Slots) {
        assert!(catch_unwind(AssertUnwindSafe(|| wake.ready(SLOT))).is_err());
    }
    if completed_before_cleanup == Ok(expected) {
        if matches!(case, Case::Slots) {
            assert!(slots_before_cleanup.contains(&SLOT));
        } else {
            assert!(
                slots_before_cleanup.is_empty(),
                "Delivery must consume the ready slot"
            );
        }
    }
    eprintln!(
        "CONFIGURE_RECORD_RETENTION_ORACLE receipt case={case:?} retained={retained} before_cleanup={completed_before_cleanup:?} native_join={joined:?} tcp_eof=true closed=true poison=preserved"
    );
    assert!(
        retained && completed_before_cleanup == Ok(expected),
        "{NEGATIVE} retained={retained} before_cleanup={completed_before_cleanup:?}",
    );
    eprintln!("{COMPLETE} case={case:?}");
    drop(session);
}

#[test]
fn configure_notification_poison_retains_record_for_terminal_wake() {
    bounded(
        "configure_notification_poison_retains_record_for_terminal_wake",
        Case::Notification,
    );
}

#[test]
fn configure_slots_poison_retains_record_for_terminal_wake() {
    bounded(
        "configure_slots_poison_retains_record_for_terminal_wake",
        Case::Slots,
    );
}
