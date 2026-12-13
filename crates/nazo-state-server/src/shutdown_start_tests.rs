use super::*;
use std::{sync::mpsc, time::Duration};

fn finishing(shared: &Waiters) -> Arc<Attempt> {
    let attempt = Arc::new(Attempt {
        generation: 1,
        phase: AtomicU8::new(FINISHING),
        deadline: Mutex::new(None),
    });
    *shared.shutdown.active.lock().unwrap() = Some(attempt.clone());
    attempt
}

#[test]
fn cold_creation_remains_resumable_after_failed_save() {
    let shared = Waiters::default();
    let shutdown = &shared.shutdown;
    let failed = finishing(&shared);
    assert_eq!(shutdown.while_running(|| Ok(13)).unwrap(), 13);
    shutdown.finish(&shared, &failed, Err(io::Error::other("test save failure")));
    assert!(!shutdown.stopped());
    assert_eq!(shutdown.while_running(|| Ok(17)).unwrap(), 17);

    let terminal = finishing(&shared);
    shutdown.finish(&shared, &terminal, Ok(()));
    assert!(shutdown.stopped());
    let error = shutdown
        .while_running(|| -> io::Result<()> { panic!("created a worker after terminal stop") })
        .unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotConnected);
}

#[test]
fn terminal_stop_waits_for_cold_creation_readiness() {
    let shared = Arc::new(Waiters::default());
    let attempt = finishing(&shared);
    let (enter, entered) = mpsc::channel();
    let (stop, stopping) = mpsc::channel();
    let finish_shared = shared.clone();
    let finish = std::thread::spawn(move || {
        entered.recv_timeout(Duration::from_secs(3)).unwrap();
        stop.send(()).unwrap();
        finish_shared
            .shutdown
            .finish(&finish_shared, &attempt, Ok(()));
    });
    shared
        .shutdown
        .while_running(|| {
            enter.send(()).unwrap();
            stopping.recv_timeout(Duration::from_secs(3)).unwrap();
            assert!(!shared.shutdown.stopped());
            Ok(())
        })
        .unwrap();
    finish.join().unwrap();
    assert!(shared.shutdown.stopped());
}

#[test]
fn cold_creation_unwind_does_not_poison_the_live_lifecycle() {
    let shared = Waiters::default();
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            shared
                .shutdown
                .while_running(|| -> io::Result<()> { panic!("cold start panic") })
        }))
        .is_err()
    );
    assert_eq!(shared.shutdown.while_running(|| Ok(23)).unwrap(), 23);
    let terminal = finishing(&shared);
    shared.shutdown.finish(&shared, &terminal, Ok(()));
    assert!(shared.shutdown.stopped());
}
