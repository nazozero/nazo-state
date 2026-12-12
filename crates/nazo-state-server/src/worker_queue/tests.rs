use super::*;
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::Duration,
};

const LIMIT: Duration = Duration::from_secs(10);

struct Exited(Arc<AtomicUsize>);
impl Drop for Exited {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::Release);
    }
}

#[test]
fn unused_stop_does_not_start_and_late_activation_is_rejected() {
    let queue = Queue::<()>::default();
    assert!(queue.join().is_err());
    queue.request_stop();
    queue.join().unwrap();
    queue.request_stop();
    queue.join().unwrap();
    let result = queue.send((), |_, _| panic!("terminal queue started a worker"));
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::NotConnected);
}

#[test]
fn single_worker_single_slot_reuses_one_real_thread() {
    let queue = Queue::<u64, 1, 1>::default();
    let starts = AtomicUsize::new(0);
    let (completed, results) = mpsc::channel();
    let start = |index, receive: Arc<Mutex<mpsc::Receiver<u64>>>| {
        assert_eq!(index, 0);
        starts.fetch_add(1, Ordering::Relaxed);
        let completed = completed.clone();
        thread::Builder::new().spawn(move || {
            while let Ok(value) = receive.lock().unwrap().recv() {
                completed.send((value, thread::current().id())).unwrap();
            }
        })
    };
    queue.send(1, &start).unwrap().unwrap();
    let first = results.recv_timeout(LIMIT).unwrap();
    queue.send(2, &start).unwrap().unwrap();
    let second = results.recv_timeout(LIMIT).unwrap();
    assert_eq!((first.0, second.0), (1, 2));
    assert_eq!(first.1, second.1);
    assert_eq!(starts.load(Ordering::Acquire), 1);
    queue.request_stop();
    queue.join().unwrap();
}

#[test]
fn retained_queue_joins_every_worker_and_releases_inflight_source() {
    let queue = Arc::new(Queue::<Arc<()>>::default());
    let source = Arc::new(());
    let weak = Arc::downgrade(&source);
    let exited = Arc::new(AtomicUsize::new(0));
    let (entered, observe) = mpsc::sync_channel(0);
    let (release, released) = mpsc::sync_channel(0);
    let released = Arc::new(Mutex::new(released));
    queue
        .send(source, |_, receive| {
            let entered = entered.clone();
            let released = released.clone();
            let exited = exited.clone();
            thread::Builder::new().spawn(move || {
                let _exited = Exited(exited);
                loop {
                    let task = receive.lock().unwrap().recv();
                    let Ok(source) = task else { break };
                    entered.send(()).unwrap();
                    released.lock().unwrap().recv().unwrap();
                    drop(source);
                }
            })
        })
        .unwrap()
        .unwrap();
    observe.recv_timeout(LIMIT).unwrap();
    queue.request_stop();
    let (done, finished) = mpsc::sync_channel(0);
    let first = queue.clone();
    let joiner = thread::spawn(move || done.send(first.join()).unwrap());
    assert!(finished.recv_timeout(Duration::from_millis(40)).is_err());
    assert!(weak.upgrade().is_some());
    release.send(()).unwrap();
    finished.recv_timeout(LIMIT).unwrap().unwrap();
    joiner.join().unwrap();
    assert!(weak.upgrade().is_none());
    assert_eq!(exited.load(Ordering::Acquire), 4);
    queue.join().unwrap();
}

#[test]
fn partial_startup_is_joined_and_remains_retryable() {
    let queue = Queue::<()>::default();
    let exited = Arc::new(AtomicUsize::new(0));
    let result = queue.send((), |index, receive| {
        if index == 2 {
            return Err(io::Error::other("controlled third worker startup failure"));
        }
        let exited = exited.clone();
        thread::Builder::new().spawn(move || {
            let _exited = Exited(exited);
            assert!(receive.lock().unwrap().recv().is_err());
        })
    });
    assert!(result.is_err());
    assert_eq!(exited.load(Ordering::Acquire), 2);
    queue
        .send((), |_, receive| {
            thread::Builder::new().spawn(move || while receive.lock().unwrap().recv().is_ok() {})
        })
        .unwrap()
        .unwrap();
    queue.request_stop();
    queue.join().unwrap();
}

#[test]
fn one_worker_panic_does_not_skip_other_actual_joins() {
    let queue = Queue::<()>::default();
    let exited = Arc::new(AtomicUsize::new(0));
    queue
        .send((), |_, receive| {
            let exited = exited.clone();
            thread::Builder::new().spawn(move || {
                let _exited = Exited(exited);
                let task = receive.lock().unwrap().recv();
                if task.is_ok() {
                    panic!("controlled query worker panic");
                }
            })
        })
        .unwrap()
        .unwrap();
    queue.request_stop();
    assert!(queue.join().is_err());
    assert_eq!(exited.load(Ordering::Acquire), 4);
    assert!(queue.join().is_err());
}

#[test]
fn self_join_is_rejected_while_another_owner_already_joins() {
    let queue = Arc::new(Queue::<()>::default());
    let (entered, observe) = mpsc::sync_channel(0);
    let (run, ready) = mpsc::sync_channel(0);
    let ready = Arc::new(Mutex::new(ready));
    let (self_result, self_observed) = mpsc::sync_channel(0);
    queue
        .send((), |_, receive| {
            let queue = queue.clone();
            let entered = entered.clone();
            let ready = ready.clone();
            let self_result = self_result.clone();
            thread::Builder::new().spawn(move || {
                let task = receive.lock().unwrap().recv();
                if task.is_ok() {
                    entered.send(()).unwrap();
                    ready.lock().unwrap().recv().unwrap();
                    self_result.send(queue.join().is_err()).unwrap();
                }
            })
        })
        .unwrap()
        .unwrap();
    observe.recv_timeout(LIMIT).unwrap();
    queue.request_stop();
    let other = queue.clone();
    let joiner = thread::spawn(move || other.join());
    // Observe actual join ownership, not elapsed time or is_finished.
    let mut state = queue.state.lock().unwrap();
    while !state.running.as_ref().unwrap().joining {
        state = queue.changed.wait_timeout(state, LIMIT).unwrap().0;
    }
    drop(state);
    run.send(()).unwrap();
    assert!(self_observed.recv_timeout(LIMIT).unwrap());
    joiner.join().unwrap().unwrap();
}

#[test]
fn startup_unwind_retains_handles_for_terminal_cleanup_without_unpoisoning() {
    let queue = Queue::<()>::default();
    let exited = Arc::new(AtomicUsize::new(0));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = queue.send((), |index, receive| {
            assert_ne!(index, 2, "controlled startup unwind");
            let exited = exited.clone();
            thread::Builder::new().spawn(move || {
                let _exited = Exited(exited);
                assert!(receive.lock().unwrap().recv().is_err());
            })
        });
    }));
    assert!(result.is_err());
    assert!(queue.state.is_poisoned());
    queue.request_stop();
    queue.join().unwrap();
    assert!(queue.state.is_poisoned());
    assert_eq!(exited.load(Ordering::Acquire), 2);
}

struct PanickingPayload(mpsc::Sender<()>);
impl Drop for PanickingPayload {
    fn drop(&mut self) {
        let _ = self.0.send(());
        panic!("controlled panic payload destructor");
    }
}

#[test]
fn panic_payload_drops_only_after_every_join_and_final_state_publication() {
    let queue = Arc::new(Queue::<(), 2, 1>::default());
    let source = Arc::new(());
    let weak = Arc::downgrade(&source);
    let exited = Arc::new(AtomicUsize::new(0));
    let (entered, entering) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let released = Arc::new(Mutex::new(released));
    let (dropped, dropping) = mpsc::channel();
    queue
        .send((), |index, receive| {
            let exited = exited.clone();
            let dropped = dropped.clone();
            let entered = entered.clone();
            let released = released.clone();
            let source = source.clone();
            thread::Builder::new().spawn(move || {
                let _exited = Exited(exited);
                if index == 0 {
                    assert!(receive.lock().unwrap().recv().is_ok());
                    std::panic::panic_any(PanickingPayload(dropped));
                }
                let _source = source;
                entered.send(()).unwrap();
                // Disconnection also releases a failing oracle's worker.
                let _ = released.lock().unwrap().recv();
            })
        })
        .unwrap()
        .unwrap();
    entering.recv_timeout(LIMIT).unwrap();
    drop(source);
    queue.request_stop();
    let (done, finished) = mpsc::channel();
    let first = queue.clone();
    let joiner = thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| first.join()));
        let _ = done.send(outcome.is_err());
    });
    let mut state = queue.state.lock().unwrap();
    while !state.running.as_ref().unwrap().joining {
        let (next, timeout) = queue.changed.wait_timeout(state, LIMIT).unwrap();
        assert!(
            !timeout.timed_out(),
            "first caller never acquired join ownership"
        );
        state = next;
    }
    drop(state);
    assert!(finished.recv_timeout(Duration::from_millis(40)).is_err());
    assert!(
        dropping.try_recv().is_err(),
        "payload dropped before the remaining real join"
    );
    assert!(weak.upgrade().is_some());
    let (other_done, other_finished) = mpsc::channel();
    let second = queue.clone();
    let other = thread::spawn(move || {
        let _ = other_done.send(second.join());
    });
    assert!(
        other_finished
            .recv_timeout(Duration::from_millis(40))
            .is_err()
    );
    release.send(()).unwrap();
    assert!(
        finished.recv_timeout(LIMIT).unwrap(),
        "the controlled payload destructor must unwind its caller"
    );
    dropping.recv_timeout(LIMIT).unwrap();
    assert!(other_finished.recv_timeout(LIMIT).unwrap().is_err());
    joiner.join().unwrap();
    other.join().unwrap();
    assert!(weak.upgrade().is_none());
    assert_eq!(exited.load(Ordering::Acquire), 2);
    let state = queue.state.lock().unwrap();
    let running = state.running.as_ref().unwrap();
    assert!(!running.joining && running.outcome.unwrap().is_err());
    assert!(running.threads.iter().all(|thread| thread.handle.is_none()));
    drop(state);
    assert!(queue.join().is_err());
}

#[test]
fn partial_startup_payload_drop_cannot_leave_starting_or_detach_a_worker() {
    let queue = Arc::new(Queue::<(), 3, 1>::default());
    let source = Arc::new(());
    let weak = Arc::downgrade(&source);
    let exited = Arc::new(AtomicUsize::new(0));
    let (entered, entering) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let released = Arc::new(Mutex::new(released));
    let (dropped, dropping) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    let first = queue.clone();
    let observed = exited.clone();
    let caller = thread::spawn(move || {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            first.send((), |index, _receive| {
                if index == 2 {
                    return Err(io::Error::other("controlled third worker startup failure"));
                }
                let exited = observed.clone();
                let dropped = dropped.clone();
                let entered = entered.clone();
                let released = released.clone();
                let source = source.clone();
                thread::Builder::new().spawn(move || {
                    let _exited = Exited(exited);
                    if index == 0 {
                        std::panic::panic_any(PanickingPayload(dropped));
                    }
                    let _source = source;
                    entered.send(()).unwrap();
                    let _ = released.lock().unwrap().recv();
                })
            })
        }));
        let _ = done.send(outcome.is_err());
    });
    entering.recv_timeout(LIMIT).unwrap();
    assert!(finished.recv_timeout(Duration::from_millis(40)).is_err());
    assert!(dropping.try_recv().is_err());
    assert!(weak.upgrade().is_some());
    {
        let state = queue.state.lock().unwrap();
        assert!(state.starting && state.running.is_none());
    }
    release.send(()).unwrap();
    assert!(finished.recv_timeout(LIMIT).unwrap());
    dropping.recv_timeout(LIMIT).unwrap();
    caller.join().unwrap();
    assert_eq!(exited.load(Ordering::Acquire), 2);
    assert!(weak.upgrade().is_none());
    assert!(!queue.state.is_poisoned());
    {
        let state = queue.state.lock().unwrap();
        assert!(!state.starting && state.running.is_none() && !state.closed);
    }
    queue
        .send((), |_, receive| {
            thread::Builder::new().spawn(move || while receive.lock().unwrap().recv().is_ok() {})
        })
        .unwrap()
        .unwrap();
    queue.request_stop();
    queue.join().unwrap();
}
