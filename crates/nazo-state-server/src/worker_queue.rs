//! Bounded, lazily started background queues with explicit service ownership.
//! The service owner closes admission before requesting stop, then joins outside
//! all command/storage guards. An unused queue allocates and starts nothing.
use std::{
    any::Any,
    io,
    sync::{Arc, Condvar, Mutex, mpsc},
    thread::JoinHandle,
};

pub(crate) struct Queue<T, const WORKERS: usize = 4, const CAPACITY: usize = 64> {
    state: Mutex<State<T>>,
    changed: Condvar,
}
struct State<T> {
    closed: bool,
    starting: bool,
    running: Option<Box<Running<T>>>,
}
struct Running<T> {
    sender: Option<mpsc::SyncSender<T>>,
    threads: Vec<Thread>,
    joining: bool,
    outcome: Option<Result<(), &'static str>>,
}
struct Thread {
    id: std::thread::ThreadId,
    handle: Option<JoinHandle<()>>,
}
impl<T, const WORKERS: usize, const CAPACITY: usize> Default for Queue<T, WORKERS, CAPACITY> {
    fn default() -> Self {
        assert!(WORKERS != 0 && CAPACITY != 0);
        Self {
            state: Mutex::new(State {
                closed: false,
                starting: false,
                running: None,
            }),
            changed: Condvar::new(),
        }
    }
}

// A panic during OS thread creation cannot leave join waiting on an initializer
// that no longer exists. Handles already created remain owned by the queue.
struct Starting<'a, T> {
    state: &'a mut State<T>,
    changed: &'a Condvar,
    armed: bool,
}
impl<T> Drop for Starting<'_, T> {
    fn drop(&mut self) {
        if self.armed {
            self.state.closed = true;
            self.state.starting = false;
            if let Some(running) = &mut self.state.running {
                running.sender.take();
            }
            self.changed.notify_all();
        }
    }
}

struct Joined(Vec<Box<dyn Any + Send>>);
impl Joined {
    fn outcome(&self) -> Result<(), &'static str> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err("background worker panicked")
        }
    }
}

fn join_all(threads: impl IntoIterator<Item = JoinHandle<()>>) -> Joined {
    let mut panics = Vec::new();
    for thread in threads {
        if let Err(payload) = thread.join() {
            // Dropping a panic payload can itself panic. Retain it until every
            // real handle is joined and the caller publishes its final state.
            panics.push(payload);
        }
    }
    Joined(panics)
}

impl<T: Send + 'static, const WORKERS: usize, const CAPACITY: usize> Queue<T, WORKERS, CAPACITY> {
    /// The fixed-size pool is allocated only when first used. The factory runs
    /// only on activation; an initialized queue uses one queue mutex per send.
    pub(crate) fn send(
        &self,
        task: T,
        mut start: impl FnMut(usize, Arc<Mutex<mpsc::Receiver<T>>>) -> io::Result<JoinHandle<()>>,
    ) -> io::Result<Result<(), mpsc::TrySendError<T>>> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| io::Error::other("background queue owner poisoned"))?;
        while state.starting {
            state = self
                .changed
                .wait(state)
                .map_err(|_| io::Error::other("background queue owner poisoned"))?;
        }
        if state.closed {
            return Err(io::ErrorKind::NotConnected.into());
        }
        if state.running.is_none() {
            let (sender, receive) = mpsc::sync_channel(CAPACITY);
            let receive = Arc::new(Mutex::new(receive));
            state.starting = true;
            state.running = Some(Box::new(Running {
                sender: Some(sender),
                threads: Vec::with_capacity(WORKERS),
                joining: false,
                outcome: None,
            }));
            let mut starting = Starting {
                state: &mut state,
                changed: &self.changed,
                armed: true,
            };
            let mut failure = None;
            for index in 0..WORKERS {
                match start(index, receive.clone()) {
                    Ok(thread) => {
                        starting
                            .state
                            .running
                            .as_mut()
                            .expect("background queue is initializing")
                            .threads
                            .push(Thread {
                                id: thread.thread().id(),
                                handle: Some(thread),
                            });
                    }
                    Err(error) => {
                        failure = Some(error);
                        break;
                    }
                }
            }
            starting.armed = false;
            drop(starting);
            if let Some(error) = failure {
                let mut partial = state
                    .running
                    .take()
                    .expect("background queue is initializing");
                let sender = partial.sender.take();
                drop(state);
                drop(sender);
                // No Task was published. Reap every partially started worker
                // before permitting a retry or completing a concurrent stop.
                let joined = join_all(
                    partial
                        .threads
                        .into_iter()
                        .filter_map(|thread| thread.handle),
                );
                let outcome = joined.outcome();
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                state.starting = false;
                self.changed.notify_all();
                drop(state);
                drop(joined);
                return Err(outcome.err().map_or(error, io::Error::other));
            }
            state.starting = false;
            self.changed.notify_all();
        }
        Ok(state
            .running
            .as_ref()
            .and_then(|running| running.sender.as_ref())
            .expect("an open initialized queue owns its sender")
            .try_send(task))
    }

    /// Permanent, cold closure. Existing tasks retain the original FIFO/worker
    /// processing semantics; the caller closes their client records separately.
    pub(crate) fn request_stop(&self) {
        let sender = {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            state.closed = true;
            state
                .running
                .as_mut()
                .and_then(|running| running.sender.take())
        };
        drop(sender);
        self.changed.notify_all();
    }

    /// The sole lifecycle owner calls this after request_stop and outside all
    /// query/command/storage guards. Concurrent callers wait for actual joins.
    pub(crate) fn join(&self) -> io::Result<()> {
        let current = std::thread::current().id();
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if !state.closed {
            return Err(io::Error::other(
                "background queue must be stopped before join",
            ));
        }
        loop {
            if state.starting {
                state = self.changed.wait(state).unwrap_or_else(|p| p.into_inner());
                continue;
            }
            let Some(running) = state.running.as_mut() else {
                return Ok(());
            };
            if running.threads.iter().any(|thread| thread.id == current) {
                return Err(io::Error::other("background worker cannot join itself"));
            }
            if let Some(outcome) = running.outcome {
                return outcome.map_err(io::Error::other);
            }
            if running.joining {
                state = self.changed.wait(state).unwrap_or_else(|p| p.into_inner());
                continue;
            }
            running.joining = true;
            self.changed.notify_all();
            let threads: Vec<_> = running
                .threads
                .iter_mut()
                .filter_map(|thread| thread.handle.take())
                .collect();
            drop(state);
            let joined = join_all(threads);
            let outcome = joined.outcome();
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            let running = state
                .running
                .as_mut()
                .expect("joined queue owner is retained");
            running.outcome = Some(outcome);
            running.joining = false;
            self.changed.notify_all();
            drop(state);
            // All workers and TLS are gone, and concurrent callers can observe
            // the sticky outcome even if a payload destructor unwinds this one.
            drop(joined);
            return outcome.map_err(io::Error::other);
        }
    }
}

#[cfg(test)]
#[path = "worker_queue/tests.rs"]
mod tests;
