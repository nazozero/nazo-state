//! Exercise the launchers used by the real bus, not a reservation's Drop in isolation.
use super::lifecycle::Launcher;

// Preserve the original capacity/retry controls with real native handles.
// These fixture launchers do not claim cold-reaper or capture acceptance.
fn spawn_incoming(
    active: &std::sync::Arc<std::sync::atomic::AtomicUsize>,
    work: impl FnOnce() + Send + 'static,
) -> std::io::Result<Option<std::thread::JoinHandle<()>>> {
    super::spawn_incoming(Launcher::untracked(), active, work)
}

fn spawn_outgoing<F: FnOnce() + Send + 'static>(
    running: &std::sync::Arc<std::sync::Mutex<std::collections::BTreeSet<std::net::SocketAddr>>>,
    target: std::net::SocketAddr,
    work: impl FnOnce() -> F,
) -> std::io::Result<Option<std::thread::JoinHandle<()>>> {
    super::spawn_outgoing(Launcher::untracked(), running, target, work)
}
use std::{
    cell::Cell,
    collections::BTreeSet,
    io,
    net::SocketAddr,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc,
    },
    time::Duration,
};

thread_local! {
    static REJECT_NEXT: Cell<Option<&'static str>> = const { Cell::new(None) };
}

pub(super) fn reject_if_armed(name: &'static str) -> io::Result<()> {
    if REJECT_NEXT.get() == Some(name) {
        REJECT_NEXT.set(None);
        Err(io::Error::other("injected cluster worker spawn rejection"))
    } else {
        Ok(())
    }
}

pub(super) fn reject_next<R>(name: &'static str, run: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            REJECT_NEXT.set(None);
        }
    }
    assert!(REJECT_NEXT.replace(Some(name)).is_none());
    let _reset = Reset;
    run()
}

fn target(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

#[test]
fn incoming_spawn_failure_releases_capacity_and_allows_retry() {
    let active = Arc::new(AtomicUsize::new(0));
    let ran = Arc::new(AtomicBool::new(false));
    let child = ran.clone();
    let rejected = reject_next("nazo-cluster-link", || {
        spawn_incoming(&active, move || child.store(true, Ordering::Relaxed))
    });
    assert_eq!(rejected.unwrap_err().kind(), io::ErrorKind::Other);
    let after_failure = active.load(Ordering::Acquire);
    let retry = spawn_incoming(&active, || {}).unwrap().unwrap();
    retry.join().unwrap();
    assert!(!ran.load(Ordering::Relaxed));
    assert_eq!(
        (after_failure, active.load(Ordering::Acquire)),
        (0, 0),
        "a rejected spawn must not consume an incoming slot"
    );
}

#[test]
fn incoming_worker_unwind_releases_capacity_and_allows_retry() {
    let active = Arc::new(AtomicUsize::new(0));
    let failed = spawn_incoming(&active, || panic!("incoming worker oracle"))
        .unwrap()
        .unwrap();
    assert!(failed.join().is_err());
    let after_unwind = active.load(Ordering::Acquire);
    spawn_incoming(&active, || {})
        .unwrap()
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(
        (after_unwind, active.load(Ordering::Acquire)),
        (0, 0),
        "an unwound worker must not consume an incoming slot"
    );
}

#[test]
fn outgoing_spawn_failure_releases_target_and_allows_retry() {
    let running = Arc::new(Mutex::new(BTreeSet::new()));
    let target = target(11001);
    let ran = Arc::new(AtomicBool::new(false));
    let child = ran.clone();
    let rejected = reject_next("nazo-cluster-ping", || {
        spawn_outgoing(&running, target, || {
            move || child.store(true, Ordering::Relaxed)
        })
    });
    assert_eq!(rejected.unwrap_err().kind(), io::ErrorKind::Other);
    let after_failure = running.lock().unwrap().contains(&target);
    let retry = spawn_outgoing(&running, target, || || {}).unwrap();
    let retried = retry.is_some();
    if let Some(worker) = retry {
        worker.join().unwrap();
    }
    assert!(!ran.load(Ordering::Relaxed));
    assert_eq!(
        (
            after_failure,
            retried,
            running.lock().unwrap().contains(&target)
        ),
        (false, true, false),
        "a rejected spawn must not suppress every later retry for its target"
    );
}

#[test]
fn outgoing_worker_unwind_releases_target_and_allows_retry() {
    let running = Arc::new(Mutex::new(BTreeSet::new()));
    let target = target(11002);
    let failed = spawn_outgoing(&running, target, || || panic!("outgoing worker oracle"))
        .unwrap()
        .unwrap();
    assert!(failed.join().is_err());
    let after_unwind = running.lock().unwrap().contains(&target);
    let retry = spawn_outgoing(&running, target, || || {}).unwrap();
    let retried = retry.is_some();
    if let Some(worker) = retry {
        worker.join().unwrap();
    }
    assert_eq!(
        (
            after_unwind,
            retried,
            running.lock().unwrap().contains(&target)
        ),
        (false, true, false),
        "an unwound worker must not suppress every later retry for its target"
    );
}

#[test]
fn incoming_limit_still_rejects_the_129th_slot_and_recovers() {
    // Represent 127 existing slots without starting 127 unnecessary threads.
    let active = Arc::new(AtomicUsize::new(127));
    let (entered, ready) = mpsc::sync_channel(1);
    let (release, released) = mpsc::sync_channel(1);
    let worker = spawn_incoming(&active, move || {
        entered.send(()).unwrap();
        let _ = released.recv();
    })
    .unwrap()
    .unwrap();
    ready.recv_timeout(Duration::from_secs(10)).unwrap();
    let ran = Arc::new(AtomicBool::new(false));
    let child = ran.clone();
    let rejected = spawn_incoming(&active, move || child.store(true, Ordering::Relaxed)).unwrap();
    let while_live = active.load(Ordering::Acquire);
    release.send(()).unwrap();
    worker.join().unwrap();
    assert!(rejected.is_none());
    assert!(!ran.load(Ordering::Relaxed));
    assert_eq!((while_live, active.load(Ordering::Acquire)), (128, 127));
    spawn_incoming(&active, || {})
        .unwrap()
        .unwrap()
        .join()
        .unwrap();
    assert_eq!(active.load(Ordering::Acquire), 127);
}

#[test]
fn outgoing_duplicate_keeps_one_worker_and_does_not_block_another_target() {
    let running = Arc::new(Mutex::new(BTreeSet::new()));
    let first = target(11003);
    let second = target(11004);
    let (entered, ready) = mpsc::sync_channel(1);
    let (release, released) = mpsc::sync_channel(1);
    let worker = spawn_outgoing(&running, first, || {
        move || {
            entered.send(()).unwrap();
            let _ = released.recv();
        }
    })
    .unwrap()
    .unwrap();
    ready.recv_timeout(Duration::from_secs(10)).unwrap();
    let constructed = Cell::new(false);
    let duplicate = spawn_outgoing(&running, first, || {
        constructed.set(true);
        || {}
    })
    .unwrap();
    spawn_outgoing(&running, second, || || {})
        .unwrap()
        .unwrap()
        .join()
        .unwrap();
    let while_live = running.lock().unwrap().iter().copied().collect::<Vec<_>>();
    release.send(()).unwrap();
    worker.join().unwrap();
    assert!(duplicate.is_none());
    assert!(
        !constructed.get(),
        "duplicate targets must not construct another worker"
    );
    assert_eq!(while_live, [first]);
    assert!(running.lock().unwrap().is_empty());
}
