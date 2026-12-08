//! Stream readiness is scoped by physical key and consumer group. One
//! group's delivery cannot take another group's wakeup.
use crate::{
    commands::{self, groups},
    database::Database,
    engine::Engine,
    resp_codec::RespVersion,
    session::Wake,
};
use nazo_state::DatabaseId;
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const MAX_KEY: usize = 4096;
const MAX_NAME: usize = 256;
const MAX_WAITERS: usize = 4096;
const MAX_WAIT_BYTES: usize = 16 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Broker {
    active: AtomicBool,
    state: Mutex<State>,
}

type GroupQueues = BTreeMap<Vec<u8>, VecDeque<Waiter>>;

#[derive(Default)]
struct State {
    next: u64,
    registrations: usize,
    bytes: usize,
    keys: BTreeMap<Vec<u8>, GroupQueues>,
}

struct Waiter {
    id: u64,
    wake: Arc<Wake>,
    slot: usize,
}

impl Waiter {
    fn ready(&self) {
        self.wake.ready(self.slot);
    }
}

impl Broker {
    pub(super) fn changed(&self, db: DatabaseId, key: &[u8], group: Option<&[u8]>) {
        if self.active.load(Ordering::Acquire) {
            db.with_key(key, |key| {
                let state = self.state.lock().unwrap();
                let Some(queues) = state.keys.get(key) else {
                    return;
                };
                if let Some(name) = group {
                    if let Some(w) = queues.get(name).and_then(|q| q.front()) {
                        w.ready();
                    }
                } else {
                    for w in queues.values().filter_map(|q| q.front()) {
                        w.ready();
                    }
                }
            });
        }
    }
}

pub(super) struct Block {
    broker: Arc<Broker>,
    id: u64,
    bytes: usize,
    db: DatabaseId,
    // Ordered, including duplicates for Redis-compatible response order.
    keys: Vec<(Vec<u8>, Vec<u8>)>,
    group: Vec<u8>,
    consumer: Vec<u8>,
    count: usize,
    no_ack: bool,
    pub(super) deadline: Option<Instant>,
}

impl Block {
    pub(super) fn register(
        broker: &Arc<Broker>,
        db: DatabaseId,
        wake: Arc<Wake>,
        slot: usize,
        request: groups::Read<'_>,
        timeout_ms: u64,
    ) -> Result<Self, &'static str> {
        let deadline = if timeout_ms == 0 {
            None
        } else {
            Some(
                Instant::now()
                    .checked_add(Duration::from_millis(timeout_ms))
                    .ok_or("-ERR timeout exceeds service range")?,
            )
        };
        let spec = request.delivery;
        if [spec.group, spec.consumer]
            .iter()
            .any(|name| name.is_empty() || name.len() > MAX_NAME)
        {
            return Err("-ERR stream group or consumer name outside service range");
        }
        let mut keys = Vec::new();
        let mut bytes = spec.group.len() + spec.consumer.len();
        for key in request.keys() {
            if key.len() > MAX_KEY {
                return Err("-ERR blocking stream key too large");
            }
            let physical = db.with_key(key, <[u8]>::to_vec);
            bytes += key.len() + 2 * physical.len() + spec.group.len() + 192;
            keys.push((key.to_vec(), physical));
        }
        let mut state = broker.state.lock().unwrap();
        if state.registrations == MAX_WAITERS || state.bytes + bytes > MAX_WAIT_BYTES {
            return Err("-ERR blocking stream wait budget exceeded");
        }
        let id = state.next;
        state.next += 1;
        state.registrations += 1;
        state.bytes += bytes;
        for (i, (_, key)) in keys.iter().enumerate() {
            if keys[..i].iter().any(|(_, prev)| prev == key) {
                continue;
            }
            state
                .keys
                .entry(key.clone())
                .or_default()
                .entry(spec.group.to_vec())
                .or_default()
                .push_back(Waiter {
                    id,
                    slot,
                    wake: wake.clone(),
                });
        }
        broker.active.store(true, Ordering::Release);
        Ok(Self {
            broker: broker.clone(),
            id,
            bytes,
            db,
            keys,
            group: spec.group.to_vec(),
            consumer: spec.consumer.to_vec(),
            count: spec.count,
            no_ack: spec.no_ack,
            deadline,
        })
    }

    pub(super) fn poll(
        &self,
        db: &impl Engine,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        self.poll_inner(db, version, out, true)
    }

    pub(super) fn initial(
        &self,
        db: &impl Engine,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        self.poll_inner(db, version, out, false)
    }

    fn poll_inner(
        &self,
        db: &impl Engine,
        version: RespVersion,
        out: &mut Vec<u8>,
        timed: bool,
    ) -> io::Result<bool> {
        if timed && self.deadline.is_some_and(|t| t <= Instant::now()) {
            out.extend_from_slice(if version == RespVersion::Resp3 {
                b"_\r\n"
            } else {
                b"*-1\r\n"
            });
            return Ok(true);
        }
        const MAX_STREAMS: usize = 16;
        let mut eligible = [false; MAX_STREAMS];
        {
            let state = self.broker.state.lock().unwrap();
            for ((_, key), flag) in self.keys.iter().zip(&mut eligible) {
                *flag = state.keys[key][self.group.as_slice()]
                    .front()
                    .is_some_and(|w| w.id == self.id);
            }
        }
        let spec = groups::Delivery {
            group: &self.group,
            consumer: &self.consumer,
            count: self.count,
            no_ack: self.no_ack,
        };
        let start = out.len();
        let db = Database::new(db, self.db.0);
        let result = spec.atomic(
            &db,
            self.keys
                .iter()
                .zip(eligible)
                .map(|((key, _), yes)| (key.as_slice(), b">".as_slice(), yes)),
            out,
            version,
        );
        match result {
            Ok(false) => {
                out.truncate(start);
                Ok(false)
            }
            Ok(true) => Ok(true),
            Err(e) => {
                out.truncate(start);
                if e.kind() == io::ErrorKind::InvalidInput {
                    commands::native_error(out, &e);
                    Ok(true)
                } else {
                    Err(e)
                }
            }
        }
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        let mut state = self.broker.state.lock().unwrap();
        for (_, key) in &self.keys {
            if let Some(groups) = state.keys.get_mut(key) {
                if let Some(queue) = groups.get_mut(self.group.as_slice()) {
                    let was_head = queue.front().is_some_and(|w| w.id == self.id);
                    queue.retain(|w| w.id != self.id);
                    if queue.is_empty() {
                        groups.remove(self.group.as_slice());
                    } else if was_head {
                        queue.front().unwrap().ready();
                    }
                }
                if groups.is_empty() {
                    state.keys.remove(key);
                }
            }
        }
        state.registrations -= 1;
        state.bytes -= self.bytes;
        if state.registrations == 0 {
            self.broker.active.store(false, Ordering::Release);
        }
    }
}

pub(super) fn parse_command<'a>(
    args: crate::resp::Args<'a>,
    out: &mut Vec<u8>,
) -> Option<groups::Read<'a>> {
    match groups::Read::parse(args) {
        Ok(read) => Some(read),
        Err(e) => {
            commands::native_error(out, &e);
            None
        }
    }
}
