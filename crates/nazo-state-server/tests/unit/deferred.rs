use super::*;
use std::{sync::mpsc, time::Duration};

#[test]
fn native_tasks_progress_while_all_script_workers_are_occupied() {
    enum Work {
        Script(Option<SharedSlot>),
        Native(mpsc::Sender<()>),
    }
    let lanes = Lanes::<Work>::default();
    let (native, native_name, _) = lanes.select(Lane::Native);
    let script_lane = || lanes.select(Lane::Script { long_running: true });
    let (first, _, slot) = script_lane();
    assert!(std::ptr::eq(first, native));
    assert!(slot.is_some());
    drop(slot);
    let (entered, ready) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let held = Arc::new(Mutex::new(held));
    let timeout = Duration::from_secs(5);
    let reject = || io::Error::other("queue full");
    // The first submission installs the handler for the lifetime of the queue.
    let worker = || {
        let entered = entered.clone();
        let held = held.clone();
        move |task| match task {
            Work::Script(permit) => {
                entered.send(()).unwrap();
                let _ = held.lock().unwrap().recv();
                drop(permit);
            }
            Work::Native(done) => done.send(()).unwrap(),
        }
    };
    for index in 0..5 {
        let (script, script_name, slot) = script_lane();
        assert_eq!(std::ptr::eq(script, native), index == 0);
        script
            .submit(Work::Script(slot), script_name, worker, reject)
            .unwrap();
        ready.recv_timeout(timeout).unwrap();
    }
    let (done, response) = mpsc::channel();
    native
        .submit(Work::Native(done), native_name, worker, reject)
        .unwrap();
    response.recv_timeout(timeout).unwrap();
    drop(release);
}

#[test]
fn worker_mode_spans_only_overlapping_executions() {
    let waiters = Waiters::default();
    let barrier = Barrier::new(&waiters.modes);
    let (_, _, queued) = waiters
        .deferred
        .queues
        .select(Lane::Script { long_running: true });
    assert!(barrier.poll());
    let first = ActiveTurn::enter(&waiters).unwrap();
    let second = ActiveTurn::enter(&waiters).unwrap();
    drop(first);
    assert!(!barrier.poll());
    drop(second);
    assert!(barrier.poll());
    drop(queued);
}
