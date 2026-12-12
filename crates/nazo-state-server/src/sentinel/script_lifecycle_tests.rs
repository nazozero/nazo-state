use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener},
    panic::{AssertUnwindSafe, catch_unwind},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};

const CHILD_ENV: &str = "NAZO_F_SENTINEL_SCRIPT_CHILD";

#[test]
fn owned_script_child() {
    if std::env::var(CHILD_ENV).ok().as_deref() != Some("1") {
        return;
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    println!(
        "\nF_SENTINEL_SCRIPT_ADDRESS {}",
        listener.local_addr().unwrap()
    );
    io::stdout().flush().unwrap();
    thread::sleep(Duration::from_secs(30));
    drop(listener);
    panic!("parent did not stop the controlled Sentinel child");
}

struct OwnedChild(Option<Child>);
impl Drop for OwnedChild {
    fn drop(&mut self) {
        if let Some(child) = self.0.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}
fn running_child() -> (OwnedChild, SocketAddr) {
    let child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "sentinel::scripts::lifecycle_tests::owned_script_child",
            "--nocapture",
            "--test-threads=1",
        ])
        .env(CHILD_ENV, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut child = OwnedChild(Some(child));
    let mut output = BufReader::new(child.0.as_mut().unwrap().stdout.take().unwrap());
    let mut line = String::new();
    loop {
        line.clear();
        assert_ne!(
            output.read_line(&mut line).unwrap(),
            0,
            "controlled child exited before readiness"
        );
        if let Some(address) = line.strip_prefix("F_SENTINEL_SCRIPT_ADDRESS ") {
            return (child, address.trim().parse().unwrap());
        }
    }
}
fn with_running_child(queue: &Queue) -> SocketAddr {
    let (mut child, address) = running_child();
    queue.0.lock().unwrap().jobs.push_back(Job {
        args: vec!["owned-libtest-child".into()],
        child: child.0.take(),
        at: Instant::now(),
        attempts: 1,
    });
    address
}
fn poison(queue: &Queue) {
    assert!(
        catch_unwind(AssertUnwindSafe(|| {
            let _guard = queue.0.lock().unwrap();
            panic!("controlled Sentinel queue poison");
        }))
        .is_err()
    );
}

#[test]
fn permanent_script_stop_rejects_new_jobs_and_retry_spawns() {
    let queue = Queue::default();
    let missing = std::env::temp_dir().join(format!(
        "nazo-missing-sentinel-script-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    assert!(!missing.exists());
    queue.push(vec![missing.to_string_lossy().into_owned()]);
    queue.tick(30_000, 0);
    assert_eq!(queue.0.lock().unwrap().jobs[0].attempts, 1);
    queue.request_stop();
    queue.push(vec!["must-not-be-enqueued".into()]);
    queue.tick(30_000, 0);
    {
        let state = queue.0.lock().unwrap();
        assert_eq!(state.jobs.len(), 1);
        assert_eq!(state.jobs[0].attempts, 1);
    }
    queue.join().unwrap();
    queue.request_stop();
    queue.push(vec!["must-not-restart".into()]);
    queue.tick(30_000, 0);
    assert_eq!(queue.counts(), (0, 0));
}

#[test]
fn poisoned_script_queue_stop_and_join_reaps_the_owned_process() {
    let queue = Queue::default();
    let address = with_running_child(&queue);
    poison(&queue);
    queue.request_stop();
    queue.join().unwrap();
    queue.join().unwrap();
    assert!(
        queue
            .0
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .jobs
            .is_empty()
    );
    // The child keeps this listener alive until process termination. The join
    // path uses Child::wait, so port release is an independent exit observation.
    let _released = TcpListener::bind(address).unwrap();
}

#[test]
fn poisoned_script_queue_drop_reaps_the_owned_process() {
    let queue = Queue::default();
    let address = with_running_child(&queue);
    poison(&queue);
    drop(queue);
    let _released = TcpListener::bind(address).unwrap();
}

#[test]
fn failed_script_reap_keeps_ownership_and_later_join_retries_it() {
    let queue = Queue::default();
    let address = with_running_child(&queue);
    let monitor = super::super::lifecycle::Owner::default();
    monitor.spawn(|| {}).unwrap();
    monitor.request_stop();
    queue.request_stop();
    queue.0.lock().unwrap().reject_reap_once = true;
    assert_eq!(
        monitor.join(&queue).unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    assert!(queue.0.lock().unwrap().jobs[0].child.is_some());
    monitor.join(&queue).unwrap();
    monitor.join(&queue).unwrap();
    assert!(queue.0.lock().unwrap().jobs.is_empty());
    let _released = TcpListener::bind(address).unwrap();
}

#[test]
fn script_poll_error_keeps_the_live_child_and_does_not_restart_it() {
    let queue = Queue::default();
    let address = with_running_child(&queue);
    let pid = queue.0.lock().unwrap().jobs[0].child.as_ref().unwrap().id();
    queue.0.lock().unwrap().reject_poll_once = true;
    queue.tick(30_000, 0);
    queue.tick(30_000, 0);
    {
        let state = queue.0.lock().unwrap();
        assert_eq!(state.jobs.len(), 1);
        assert_eq!(state.jobs[0].attempts, 1);
        assert_eq!(state.jobs[0].child.as_ref().unwrap().id(), pid);
    }
    assert!(
        TcpListener::bind(address).is_err(),
        "the original child is still alive"
    );
    queue.request_stop();
    queue.join().unwrap();
    assert_eq!(queue.counts(), (0, 0));
    let _released = TcpListener::bind(address).unwrap();
}

#[test]
fn monitor_panic_payload_follows_script_reap_and_terminal_publication() {
    use super::super::lifecycle::Owner;
    use std::sync::{Arc, mpsc};

    const WAIT: Duration = Duration::from_secs(5);
    const PROBE: Duration = Duration::from_secs(2);
    const NEGATIVE: &str = "F_SENTINEL_PAYLOAD_ORDER_NEGATIVE";

    struct Observation {
        publication: (bool, bool),
        scripts: (usize, usize),
        port_released: bool,
        caller_started: bool,
        during_drop: Result<bool, mpsc::RecvTimeoutError>,
        after_drop: mpsc::Receiver<bool>,
    }
    struct Payload {
        owner: Arc<Owner>,
        scripts: Arc<Queue>,
        address: SocketAddr,
        waiter: Arc<Mutex<Option<thread::JoinHandle<()>>>>,
        report: mpsc::Sender<Observation>,
    }
    impl Drop for Payload {
        fn drop(&mut self) {
            let publication = self.owner.publication_for_payload_test();
            let scripts = self.scripts.counts();
            let port_released = TcpListener::bind(self.address).is_ok();
            let owner = self.owner.clone();
            let queue = self.scripts.clone();
            let (entered, started) = mpsc::channel();
            let (send, completed) = mpsc::channel();
            let waiter = thread::spawn(move || {
                let _ = entered.send(());
                let sticky_error = owner.join(&queue).is_err_and(|error| {
                    error.kind() == io::ErrorKind::Other
                        && error.to_string() == "sentinel monitor panicked"
                });
                let _ = send.send(sticky_error);
            });
            *self.waiter.lock().unwrap() = Some(waiter);
            let caller_started = started.recv_timeout(WAIT).is_ok();
            let during_drop = completed.recv_timeout(PROBE);
            // The old implementation must be allowed to leave this destructor,
            // reap its real child and complete the other caller before failing.
            let _ = self.report.send(Observation {
                publication,
                scripts,
                port_released,
                caller_started,
                during_drop,
                after_drop: completed,
            });
        }
    }
    struct Cleanup {
        owner: Arc<Owner>,
        scripts: Arc<Queue>,
        waiter: Arc<Mutex<Option<thread::JoinHandle<()>>>>,
    }
    impl Drop for Cleanup {
        fn drop(&mut self) {
            self.scripts.request_stop();
            self.owner.request_stop();
            let _ = self.owner.join(&self.scripts);
            let waiter = self.waiter.lock().unwrap().take();
            if let Some(waiter) = waiter {
                let _ = waiter.join();
            }
        }
    }
    let owner = Arc::<Owner>::default();
    let scripts = Arc::<Queue>::default();
    let waiter = Arc::new(Mutex::new(None));
    let _cleanup = Cleanup {
        owner: owner.clone(),
        scripts: scripts.clone(),
        waiter: waiter.clone(),
    };
    let address = with_running_child(&scripts);
    let (report, reports) = mpsc::channel();
    let payload = Payload {
        owner: owner.clone(),
        scripts: scripts.clone(),
        address,
        waiter: waiter.clone(),
        report,
    };
    let (entered, started) = mpsc::channel();
    owner
        .spawn(move || {
            let _ = entered.send(());
            std::panic::panic_any(payload);
        })
        .unwrap();
    started.recv_timeout(WAIT).unwrap();
    owner.request_stop();
    let result = owner.join(&scripts);
    let observed = reports.recv_timeout(WAIT).unwrap();
    let returned_in_drop = matches!(&observed.during_drop, Ok(true));
    let blocked_in_drop = matches!(&observed.during_drop, Err(mpsc::RecvTimeoutError::Timeout));
    let callback_result = match observed.during_drop {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => observed.after_drop.recv_timeout(WAIT).unwrap(),
        Err(mpsc::RecvTimeoutError::Disconnected) => panic!("payload join caller disconnected"),
    };
    let waiter = waiter.lock().unwrap().take().unwrap();
    waiter.join().unwrap();
    assert!(result.is_err_and(|error| {
        error.kind() == io::ErrorKind::Other && error.to_string() == "sentinel monitor panicked"
    }));
    assert!(
        callback_result,
        "payload join caller did not return the sticky error"
    );
    assert_eq!(scripts.counts(), (0, 0));
    let _released = TcpListener::bind(address).unwrap();
    // Only this causal state, after real cleanup and both joins, earns the
    // negative marker. An ordinary readiness/receive/process timeout does not.
    assert!(
        !(observed.publication == (true, false)
            && observed.scripts == (1, 1)
            && !observed.port_released
            && observed.caller_started
            && blocked_in_drop),
        "{NEGATIVE}: payload preceded script reap and terminal publication; its join caller completed only after Drop returned and real cleanup finished"
    );
    assert_eq!(observed.publication, (false, true));
    assert_eq!(observed.scripts, (0, 0));
    assert!(observed.port_released && observed.caller_started && returned_in_drop);
}
