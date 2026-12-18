//! A single I/O owner per persistent TCP service. Completion cannot
//! overtake any previously admitted frame, even from another connection.
use super::PersistentStore;
use crate::commit::{self, Cut};
use std::{
    io,
    sync::{Arc, mpsc},
    thread,
};

type Completion = Box<dyn FnOnce(bool) + Send>;
struct Request(Cut, Option<Completion>);
impl Drop for Request {
    fn drop(&mut self) {
        if let Some(notify) = self.1.take() {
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
                for mut request in rx {
                    let cut = request.0;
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
                    if let Some(observer) = request.1.take() {
                        observer(result.is_ok())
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
        run: impl FnOnce(&mut T) -> R,
        notify: impl FnOnce(&mut T, &R) -> Option<Completion>,
    ) -> (R, bool) {
        let (r, cut) = commit::capture(self.id, || run(context));
        let wait = cut.ticket != 0 || cut.barrier;
        if wait {
            let _ = self
                .sender
                .as_ref()
                .unwrap()
                .send(Request(cut, notify(context, &r)));
        }
        (r, wait)
    }
}
