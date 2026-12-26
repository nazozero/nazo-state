use super::*;
use std::{sync::mpsc, time::Duration};

#[test]
fn native_tasks_progress_while_all_script_workers_are_occupied() {
    let lanes = Lanes::<()>::default();
    let (script, script_name) = lanes.select(Lane::Script { long_running: true });
    let (native, native_name) = lanes.select(Lane::Native);
    let (entered, ready) = mpsc::channel();
    let (release, held) = mpsc::channel::<()>();
    let held = Arc::new(Mutex::new(held));
    let timeout = Duration::from_secs(5);
    let reject = || io::Error::other("queue full");
    for _ in 0..4 {
        script
            .submit(
                (),
                script_name,
                || {
                    let entered = entered.clone();
                    let held = held.clone();
                    move |()| {
                        entered.send(()).unwrap();
                        let _ = held.lock().unwrap().recv();
                    }
                },
                reject,
            )
            .unwrap();
        ready.recv_timeout(timeout).unwrap();
    }
    let (done, response) = mpsc::channel();
    native
        .submit((), native_name, || move |()| done.send(()).unwrap(), reject)
        .unwrap();
    response.recv_timeout(timeout).unwrap();
    drop(release);
}
