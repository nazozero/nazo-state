use super::*;
use std::{
    cell::RefCell,
    sync::{Arc, Condvar, Mutex, mpsc},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Gate(Mutex<bool>, Condvar);
impl Gate {
    fn wait(&self) {
        let locked = self.0.lock().unwrap_or_else(|error| error.into_inner());
        // Do not panic in a TLS destructor, including when its test unwinds.
        drop(self.1.wait_timeout_while(locked, TIMEOUT, |open| !*open));
    }
    fn open(&self) {
        *self.0.lock().unwrap_or_else(|error| error.into_inner()) = true;
        self.1.notify_all();
    }
}

struct TlsHold {
    gate: Arc<Gate>,
    entered: mpsc::Sender<()>,
}
impl Drop for TlsHold {
    fn drop(&mut self) {
        let _ = self.entered.send(());
        self.gate.wait();
    }
}
thread_local! {
    static TLS_HOLD: RefCell<Option<TlsHold>> = const { RefCell::new(None) };
}

struct Worker {
    witness: ExitWitness,
    handle: Option<JoinHandle<()>>,
    gate: Arc<Gate>,
}
impl Worker {
    fn blocked_in_tls(panic: bool) -> Self {
        let gate = Arc::<Gate>::default();
        let held = gate.clone();
        let (captured, capturing) = mpsc::channel();
        let (entered, entering) = mpsc::channel();
        let handle = std::thread::spawn(move || {
            let witness = ExitWitness::capture();
            TLS_HOLD.with(|slot| {
                *slot.borrow_mut() = Some(TlsHold {
                    gate: held,
                    entered,
                })
            });
            captured.send(witness).unwrap();
            assert!(!panic, "expected worker panic before TLS exit");
        });
        let witness = capturing.recv_timeout(TIMEOUT).unwrap().unwrap();
        let worker = Self {
            witness,
            handle: Some(handle),
            gate,
        };
        entering.recv_timeout(TIMEOUT).unwrap();
        until(|| worker.handle.as_ref().unwrap().is_finished());
        worker
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.gate.open();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn until(mut condition: impl FnMut() -> bool) {
    let end = Instant::now() + TIMEOUT;
    while !condition() {
        assert!(Instant::now() < end, "native exit checkpoint timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn ordinary_return_requires_native_exit_then_keeps_standard_join() {
    let (send, receive) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        send.send(ExitWitness::capture()).unwrap();
        37
    });
    let witness = receive.recv_timeout(TIMEOUT).unwrap().unwrap();
    until(|| witness.exited(&handle));
    assert_eq!(handle.join().unwrap(), 37);
    drop(witness);
}

#[test]
fn finished_main_function_is_not_a_completed_tls_exit() {
    for panic in [false, true] {
        let mut worker = Worker::blocked_in_tls(panic);
        let handle = worker.handle.as_ref().unwrap();
        assert!(handle.is_finished());
        for _ in 0..4 {
            assert!(!worker.witness.exited(handle), "TLS is still held");
        }
        worker.gate.open();
        until(|| worker.witness.exited(worker.handle.as_ref().unwrap()));
        let result = worker.handle.take().unwrap().join();
        assert_eq!(result.is_err(), panic);
    }
}

#[test]
fn a_dead_witness_cannot_be_reused_for_another_finished_rust_thread() {
    let (send, receive) = mpsc::channel();
    let dead = std::thread::spawn(move || send.send(ExitWitness::capture()).unwrap());
    let witness = receive.recv_timeout(TIMEOUT).unwrap().unwrap();
    until(|| witness.exited(&dead));
    let held = Worker::blocked_in_tls(false);
    assert!(held.handle.as_ref().unwrap().is_finished());
    assert!(!witness.exited(held.handle.as_ref().unwrap()));
    dead.join().unwrap();
}

#[test]
fn probe_separates_wrong_owner_from_real_running_and_exited_tls() {
    let other = ExitWitness::capture().unwrap();
    let mut worker = Worker::blocked_in_tls(false);
    let handle = worker.handle.as_ref().unwrap();
    assert!(matches!(other.probe(handle), ExitProbe::WrongOwner));
    assert!(matches!(worker.witness.probe(handle), ExitProbe::Running));
    worker.gate.open();
    until(|| matches!(worker.witness.probe(handle), ExitProbe::Exited));
    assert!(matches!(other.probe(handle), ExitProbe::WrongOwner));
    worker.handle.take().unwrap().join().unwrap();
}
