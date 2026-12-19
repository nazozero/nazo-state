//! A single I/O owner per persistent TCP service. Completion cannot
//! overtake any previously admitted frame, even from another connection.
use super::PersistentStore;
use crate::commit::{self, Cut};
use std::{
    io,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

type Completion = Box<dyn FnOnce(bool) + Send>;
struct Request {
    cut: Cut,
    notify: Option<Completion>,
    peers: usize,
}
impl Drop for Request {
    fn drop(&mut self) {
        if let Some(notify) = self.notify.take() {
            notify(false)
        }
    }
}
pub struct CommitPort {
    id: usize,
    sender: Option<mpsc::Sender<Request>>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Drop for CommitPort {
    fn drop(&mut self) {
        drop(self.sender.take());
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}
impl CommitPort {
    pub fn new<const SYNC: bool>(store: Arc<PersistentStore<SYNC>>) -> io::Result<Option<Self>> {
        if !store.ordinary_wal() {
            return Ok(None);
        }
        let id = store.ordinary().identity();
        let (tx, rx) = mpsc::channel::<Request>();
        let worker = thread::Builder::new()
            .name("nazo-wal".into())
            .spawn(move || {
                let journal = store.ordinary();
                let mut batch = Vec::new();
                // A newly concurrent burst gets one bounded chance to join.
                // Unrelated single-connection work cannot disable its first window.
                let mut contended = true;
                while let Ok(first) = rx.recv() {
                    // One outstanding turn per connection. The connection count
                    // is only a hint, never a quorum or a durability boundary.
                    let target = first.peers.min(64);
                    let gather = SYNC && target > 1 && !first.cut.barrier;
                    batch.push(first);
                    if gather {
                        // After a solitary turn, require actual fan-in before
                        // waiting again. Bound the whole window, not each arrival.
                        let start = Instant::now();
                        while batch.len() < target {
                            let next = if !contended && batch.len() == 1 {
                                rx.try_recv().ok()
                            } else {
                                Duration::from_micros(200)
                                    .checked_sub(start.elapsed())
                                    .and_then(|left| rx.recv_timeout(left).ok())
                            };
                            let Some(next) = next else { break };
                            let control = next.cut.barrier;
                            batch.push(next);
                            if control {
                                break;
                            }
                        }
                        contended = batch.len() > 1;
                    } else {
                        contended = true;
                    }
                    for mut request in batch.drain(..) {
                        let cut = request.cut;
                        let result = (|| -> io::Result<()> {
                            journal.complete_visible(cut.ticket)?;
                            if cut.checkpoint {
                                loop {
                                    journal.drain_visible()?;
                                    let mut retry = false;
                                    let result = store.checkpoint_after(|| {
                                        if journal.caught_up() {
                                            Ok(())
                                        } else {
                                            retry = true;
                                            Err(io::ErrorKind::WouldBlock.into())
                                        }
                                    });
                                    if !retry {
                                        result?;
                                        break;
                                    }
                                }
                            } else if cut.barrier && !SYNC {
                                journal.sync_through(cut.ticket)?;
                            }
                            store.healthy()
                        })();
                        if result.is_err() {
                            journal.fence();
                        }
                        if let Some(observer) = request.notify.take() {
                            observer(result.is_ok())
                        }
                    }
                }
            })?;
        Ok(Some(Self {
            id,
            sender: Some(tx),
            worker: Some(worker),
        }))
    }
    pub fn finish_local<const SYNC: bool>(&self, store: &PersistentStore<SYNC>) -> io::Result<()> {
        if store.ordinary_wal() {
            store.ordinary().finish_local()?;
        }
        Ok(())
    }
    pub fn control_pending() -> bool {
        commit::control_pending()
    }
    pub fn pending() -> bool {
        commit::outstanding()
    }
    pub fn turn<T, R>(
        &self,
        context: &mut T,
        peers: impl FnOnce() -> usize,
        run: impl FnOnce(&mut T) -> R,
        notify: impl FnOnce(&mut T, &R) -> Option<Completion>,
    ) -> (R, bool) {
        let (r, cut) = commit::capture(self.id, || run(context));
        let wait = cut.ticket != 0 || cut.barrier;
        if wait {
            let _ = self.sender.as_ref().unwrap().send(Request {
                cut,
                notify: notify(context, &r),
                peers: peers(),
            });
        }
        (r, wait)
    }
}
