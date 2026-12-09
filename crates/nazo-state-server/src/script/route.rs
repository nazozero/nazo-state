//! Migration lookups issued during BUSY run on the script's storage owner.
//! Routing and a successful WATCH registration share one cooperative stop;
//! no reactor waits while holding, or trying to acquire, the script's shards.
use super::watch::{Scope, Token};
use crate::{client::Record, cluster::Migration};
use std::{
    io,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

pub(crate) struct Outcome {
    pub(crate) slot: Option<u16>,
    pub(crate) reply: Vec<u8>,
    pub(crate) watched: Vec<(Vec<u8>, Arc<Token>)>,
}

#[derive(Clone)]
pub(crate) struct Ticket(Arc<Mutex<Option<io::Result<Outcome>>>>);

impl Ticket {
    pub(crate) fn take(&self) -> Option<io::Result<Outcome>> {
        self.0.lock().unwrap().take()
    }
}

struct Request {
    migration: Migration,
    watch: Vec<Vec<u8>>,
    record: Weak<Record>,
    ticket: Ticket,
}

#[derive(Default)]
pub(crate) struct Queue {
    pending: AtomicBool,
    requests: Mutex<Vec<Request>>,
}

impl Queue {
    pub(crate) fn push(
        &self,
        migration: Migration,
        watch: Vec<Vec<u8>>,
        record: &Arc<Record>,
    ) -> Ticket {
        let ticket = Ticket(Arc::default());
        let mut requests = self.requests.lock().unwrap();
        requests.push(Request {
            migration,
            watch,
            record: Arc::downgrade(record),
            ticket: ticket.clone(),
        });
        self.pending.store(true, Ordering::Release);
        ticket
    }

    pub(crate) fn service(
        &self,
        scope: &Scope,
        mut present: impl FnMut(&[u8], Instant) -> io::Result<bool>,
    ) {
        if !self.pending.load(Ordering::Acquire) {
            return;
        }
        let requests = {
            let mut requests = self.requests.lock().unwrap();
            self.pending.store(false, Ordering::Release);
            std::mem::take(&mut *requests)
        };
        for request in requests {
            let Some(record) = request.record.upgrade() else {
                continue;
            };
            if record.closed.load(Ordering::Acquire) {
                continue;
            }
            let outcome = (|| {
                let mut reply = Vec::new();
                let at = Instant::now();
                let slot = request
                    .migration
                    .resolve(|key| present(key, at), &mut reply)?;
                let watched = if slot.is_some() && !request.watch.is_empty() {
                    let tokens = scope.register_at(&request.watch, at);
                    request.watch.into_iter().zip(tokens).collect()
                } else {
                    Vec::new()
                };
                Ok(Outcome {
                    slot,
                    reply,
                    watched,
                })
            })();
            *request.ticket.0.lock().unwrap() = Some(outcome);
            record.wake();
        }
    }
}

pub(crate) struct Pending {
    pub(crate) ticket: Ticket,
    pub(crate) busy: Option<&'static str>,
    pub(crate) exec: bool,
    pub(crate) watch_in_multi: bool,
}
