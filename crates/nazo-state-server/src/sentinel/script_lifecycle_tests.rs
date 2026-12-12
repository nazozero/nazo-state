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
