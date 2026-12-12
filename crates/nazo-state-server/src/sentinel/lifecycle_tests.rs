use super::super::{Sentinel, monitor};
use super::*;
use std::{
    fs::{self, OpenOptions},
    path::PathBuf,
    sync::{Arc, mpsc},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

struct Fixture {
    sentinel: Option<Arc<Sentinel>>,
    file: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let file = std::env::temp_dir().join(format!(
            "nazo-sentinel-lifecycle-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let lock = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&file)
            .unwrap();
        let sentinel = Arc::new(Sentinel {
            state: Mutex::new(Default::default()),
            address: "127.0.0.1:26379".parse().unwrap(),
            channels: Default::default(),
            scripts: Default::default(),
            lifecycle: Default::default(),
            unsynced: AtomicBool::new(false),
            _file_lock: lock,
        });
        Self {
            sentinel: Some(sentinel),
            file,
        }
    }
    fn sentinel(&self) -> &Arc<Sentinel> {
        self.sentinel.as_ref().unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if let Some(sentinel) = self.sentinel.take() {
            sentinel.request_stop();
            let _ = sentinel.join();
            drop(sentinel);
        }
        let _ = fs::remove_file(&self.file);
    }
}
fn until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !condition() {
        assert!(
            Instant::now() < deadline,
            "sentinel lifecycle control did not arrive"
        );
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn real_monitor_and_concurrent_joiners_wait_with_external_owner_retained() {
    let fixture = Fixture::new();
    let sentinel = fixture.sentinel();
    let retained = sentinel.clone();
    let state = sentinel.state.lock().unwrap();
    let baseline = Arc::strong_count(sentinel);
    monitor::start(sentinel).unwrap();
    // The production loop has upgraded its Weak and is waiting for state.
    until(|| Arc::strong_count(sentinel) == baseline + 1);
    let (entered, started) = mpsc::channel();
    let (done, completed) = mpsc::channel();
    let joiners = (0..2)
        .map(|_| {
            let sentinel = sentinel.clone();
            let entered = entered.clone();
            let done = done.clone();
            thread::spawn(move || {
                sentinel.request_stop();
                entered.send(()).unwrap();
                done.send(sentinel.join()).unwrap();
            })
        })
        .collect::<Vec<_>>();
    for _ in 0..2 {
        started.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    assert!(sentinel.lifecycle.stopped());
    assert!(matches!(
        completed.recv_timeout(Duration::from_millis(50)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    drop(state);
    for _ in 0..2 {
        completed
            .recv_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap();
    }
    for joiner in joiners {
        joiner.join().unwrap();
    }
    assert_eq!(Arc::strong_count(&retained), baseline);
    retained.request_stop();
    retained.join().unwrap();
    assert_eq!(
        monitor::start(&retained).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn controlled_monitor_panic_is_joined_and_script_cleanup_still_finishes() {
    let fixture = Fixture::new();
    let sentinel = fixture.sentinel();
    sentinel.scripts.push(vec!["never-started-script".into()]);
    let (ready, started) = mpsc::channel();
    sentinel
        .lifecycle
        .spawn(move || {
            ready.send(()).unwrap();
            panic!("controlled sentinel monitor failure");
        })
        .unwrap();
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    assert_eq!(sentinel.join().unwrap_err().kind(), io::ErrorKind::Other);
    assert_eq!(sentinel.scripts.counts(), (0, 0));
    assert_eq!(sentinel.join().unwrap_err().kind(), io::ErrorKind::Other);
}

#[test]
fn failed_monitor_start_can_be_stopped_and_joined_without_restarting() {
    let fixture = Fixture::new();
    let sentinel = fixture.sentinel();
    let error = sentinel
        .lifecycle
        .spawn_with(|| Err(io::Error::other("controlled spawn failure")))
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::Other);
    sentinel.request_stop();
    sentinel.join().unwrap();
    sentinel.join().unwrap();
    assert_eq!(
        monitor::start(sentinel).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn stop_racing_an_admitted_spawn_waits_for_the_published_actual_thread() {
    let fixture = Fixture::new();
    let sentinel = fixture.sentinel();
    let launcher = sentinel.clone();
    let (admitted, admission) = mpsc::channel();
    let (publish, publication) = mpsc::channel();
    let (entered, started) = mpsc::channel();
    let (release, finished) = mpsc::channel();
    let launch = thread::spawn(move || {
        launcher.lifecycle.spawn_with(|| {
            admitted.send(()).unwrap();
            publication.recv().unwrap();
            thread::Builder::new().spawn(move || {
                entered.send(()).unwrap();
                finished.recv().unwrap();
            })
        })
    });
    admission.recv_timeout(Duration::from_secs(5)).unwrap();
    sentinel.request_stop();
    let waiter = sentinel.clone();
    let (done, completed) = mpsc::channel();
    let joiner = thread::spawn(move || done.send(waiter.join()).unwrap());
    assert!(matches!(
        completed.recv_timeout(Duration::from_millis(50)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    publish.send(()).unwrap();
    launch.join().unwrap().unwrap();
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(matches!(
        completed.recv_timeout(Duration::from_millis(50)),
        Err(mpsc::RecvTimeoutError::Timeout)
    ));
    release.send(()).unwrap();
    completed
        .recv_timeout(Duration::from_secs(5))
        .unwrap()
        .unwrap();
    joiner.join().unwrap();
    assert_eq!(
        monitor::start(sentinel).unwrap_err().kind(),
        io::ErrorKind::Interrupted
    );
}

#[test]
fn monitor_self_join_is_rejected_and_an_external_join_still_completes() {
    let fixture = Fixture::new();
    let sentinel = fixture.sentinel();
    let weak = Arc::downgrade(sentinel);
    let (sent, received) = mpsc::channel();
    sentinel
        .lifecycle
        .spawn(move || {
            let sentinel = weak.upgrade().unwrap();
            sent.send(sentinel.join().unwrap_err().kind()).unwrap();
        })
        .unwrap();
    assert_eq!(
        received.recv_timeout(Duration::from_secs(5)).unwrap(),
        io::ErrorKind::WouldBlock
    );
    sentinel.join().unwrap();
}
