//! Stream readiness is scoped by physical key and consumer group. One
//! group's delivery cannot take another group's wakeup.
use crate::{
    commands::{self, groups},
    database::Database,
    engine::Engine,
    resp_codec::RespVersion,
    session::Wake,
};
use nazo_state::{DatabaseId, KeyWatch};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

const MAX_KEY: usize = 4096;
const MAX_NAME: usize = 256;
const MAX_WAITERS: usize = 4096;
const MAX_WAIT_BYTES: usize = 16 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Broker {
    state: Mutex<State>,
}

type GroupQueues = BTreeMap<Vec<u8>, VecDeque<Waiter>>;

#[derive(Default)]
struct State {
    next: u64,
    registrations: usize,
    bytes: usize,
    keys: BTreeMap<Vec<u8>, KeyWaiters>,
}

type Pulse = dyn Fn() + Send + Sync;
struct KeyWaiters {
    queues: GroupQueues,
    readers: Vec<Waiter>,
    pulse: Arc<Pulse>,
}

impl KeyWaiters {
    fn new(broker: &Arc<Broker>, physical: Vec<u8>) -> Self {
        let weak = Arc::downgrade(broker);
        Self {
            queues: GroupQueues::new(),
            readers: Vec::new(),
            pulse: Arc::new(move || {
                if let Some(broker) = weak.upgrade() {
                    broker.changed(&physical);
                }
            }),
        }
    }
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
    fn changed(&self, physical: &[u8]) {
        let state = self.state.lock().unwrap();
        if let Some(key) = state.keys.get(physical) {
            for w in key
                .queues
                .values()
                .filter_map(|q| q.front())
                .chain(&key.readers)
            {
                w.ready();
            }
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
    plain: Option<Vec<Vec<u8>>>,
    series: Option<commands::timeseries::Read>,
    consumer: Vec<u8>,
    count: usize,
    limits: commands::StreamLimits,
    no_ack: bool,
    claim: Option<u64>,
    claim_deadline: Option<Instant>,
    request_deadline: Option<Instant>,
    watches: Vec<KeyWatch>,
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
        Self::join(
            broker,
            db,
            wake,
            slot,
            request.keys(),
            request.delivery,
            None,
            timeout_ms,
        )
    }

    pub(super) fn plain(
        broker: &Arc<Broker>,
        database: DatabaseId,
        wake: Arc<Wake>,
        slot: usize,
        request: commands::PlainRead<'_>,
        db: &impl Engine,
    ) -> io::Result<Self> {
        let store = Database::new(db, database.0);
        let native = nazo_state::native::Native::new(commands::Adapter(&store));
        let ids = native.xread_cursors(&request.keys, &request.ids)?;
        let spec = groups::Delivery {
            group: &[],
            consumer: &[],
            count: request.count.unwrap_or(0),
            limits: request.limits,
            no_ack: false,
            claim: None,
        };
        Self::join(
            broker,
            database,
            wake,
            slot,
            request.keys.into_iter(),
            spec,
            Some(ids),
            request.block.expect("blocking request"),
        )
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, &e[1..]))
    }

    pub(super) fn timeseries(
        broker: &Arc<Broker>,
        db: DatabaseId,
        wake: Arc<Wake>,
        slot: usize,
        key: &[u8],
        request: commands::timeseries::Read,
    ) -> Result<Self, &'static str> {
        let spec = groups::Delivery {
            group: &[],
            consumer: &[],
            count: 0,
            limits: Default::default(),
            no_ack: false,
            claim: None,
        };
        let mut block = Self::join(
            broker,
            db,
            wake,
            slot,
            [key].into_iter(),
            spec,
            Some(Vec::new()),
            request.block.expect("BLOCK"),
        )?;
        block.series = Some(request);
        Ok(block)
    }

    #[allow(clippy::too_many_arguments)]
    fn join<'a>(
        broker: &Arc<Broker>,
        db: DatabaseId,
        wake: Arc<Wake>,
        slot: usize,
        stream_keys: impl Iterator<Item = &'a [u8]>,
        spec: groups::Delivery<'_>,
        plain: Option<Vec<Vec<u8>>>,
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

        if [spec.group, spec.consumer]
            .iter()
            .any(|name| name.len() > MAX_NAME)
        {
            return Err("-ERR stream group or consumer name outside service range");
        }
        let mut keys = Vec::new();
        let mut bytes = spec.group.len()
            + spec.consumer.len()
            + plain.as_ref().map_or(0, |ids| {
                ids.iter().map(|id| id.len() + size_of::<Vec<u8>>()).sum()
            });
        for key in stream_keys {
            if key.len() > MAX_KEY {
                return Err("-ERR blocking stream key too large");
            }
            let physical = db.with_key(key, <[u8]>::to_vec);
            bytes += key.len() + 4 * physical.len() + spec.group.len() + 256;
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
            let lists = state
                .keys
                .entry(key.clone())
                .or_insert_with(|| KeyWaiters::new(broker, key.clone()));
            let waiter = Waiter {
                id,
                slot,
                wake: wake.clone(),
            };
            if plain.is_some() {
                lists.readers.push(waiter);
            } else {
                lists
                    .queues
                    .entry(spec.group.to_vec())
                    .or_default()
                    .push_back(waiter);
            }
        }
        Ok(Self {
            broker: broker.clone(),
            id,
            bytes,
            db,
            keys,
            group: spec.group.to_vec(),
            plain,
            series: None,
            consumer: spec.consumer.to_vec(),
            count: spec.count,
            limits: spec.limits,
            no_ack: spec.no_ack,
            claim: spec.claim,
            claim_deadline: None,
            request_deadline: deadline,
            watches: Vec::new(),
        })
    }

    pub(super) fn deadline(&self) -> Option<Instant> {
        self.request_deadline
            .into_iter()
            .chain(self.claim_deadline)
            .chain(self.watches.iter().filter_map(KeyWatch::deadline))
            .min()
    }

    fn arm(&mut self, db: &impl Engine, now: Instant) -> io::Result<()> {
        if !self.watches.is_empty() && self.watches.iter().all(|w| w.unchanged_at(now)) {
            return Ok(());
        }
        let mut keys: Vec<_> = self.keys.iter().map(|(_, key)| key.as_slice()).collect();
        keys.sort_unstable();
        keys.dedup();
        let pulses: Vec<_> = {
            let state = self.broker.state.lock().unwrap();
            keys.iter()
                .map(|&key| state.keys[key].pulse.clone())
                .collect()
        };
        // Never take a store guard with the broker locked. Store publication
        // may hold a shard guard while delivering a pulse to the broker.
        let watches = db.watch_keys(&keys)?;
        for (watch, pulse) in watches.iter().zip(&pulses) {
            watch.wake_on_change(pulse);
        }
        self.watches = watches;
        Ok(())
    }

    pub(super) fn poll(
        &mut self,
        db: &impl Engine,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        self.poll_inner(db, version, out, true)
    }

    pub(super) fn initial(
        &mut self,
        db: &impl Engine,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        self.poll_inner(db, version, out, false)
    }

    fn poll_inner(
        &mut self,
        db: &impl Engine,
        version: RespVersion,
        out: &mut Vec<u8>,
        timed: bool,
    ) -> io::Result<bool> {
        let now = Instant::now();
        if self.series.is_none() && timed && self.request_deadline.is_some_and(|t| t <= now) {
            out.extend_from_slice(if version == RespVersion::Resp3 {
                b"_\r\n"
            } else {
                b"*-1\r\n"
            });
            return Ok(true);
        }
        if let Err(e) = self.arm(db, now) {
            return if e.kind() == io::ErrorKind::InvalidInput {
                crate::resp::error(out, "-ERR blocked stream watch limit exceeded");
                Ok(true)
            } else {
                Err(e)
            };
        }
        if let Some(request) = self.series {
            let store = Database::new(db, self.db.0);
            let at = out.len();
            return match request.render(
                &store,
                &self.keys[0].0,
                timed && self.request_deadline.is_some_and(|t| t <= now),
                out,
                version,
            ) {
                Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
                    out.truncate(at);
                    commands::native_error(out, &e);
                    Ok(true)
                }
                result => result,
            };
        }
        if let Some(ids) = &self.plain {
            let store = Database::new(db, self.db.0);
            let native = nazo_state::native::Native::new(commands::Adapter(&store));
            let keys: Vec<_> = self.keys.iter().map(|(key, _)| key.as_slice()).collect();
            let ids: Vec<_> = ids.iter().map(Vec::as_slice).collect();
            let start = out.len();
            return match commands::render_xread(
                &native,
                &keys,
                &ids,
                Some(self.count),
                self.limits,
                out,
                version,
            ) {
                Ok(false) => {
                    out.truncate(start);
                    Ok(false)
                }
                Ok(true) => Ok(true),
                Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
                    out.truncate(start);
                    commands::native_error(out, &e);
                    Ok(true)
                }
                Err(e) => Err(e),
            };
        }
        let mut eligible = [false; groups::MAX_READ_STREAMS];
        {
            let state = self.broker.state.lock().unwrap();
            for ((_, key), flag) in self.keys.iter().zip(&mut eligible) {
                *flag = state.keys[key].queues[self.group.as_slice()]
                    .front()
                    .is_some_and(|w| w.id == self.id);
            }
        }
        let spec = groups::Delivery {
            group: &self.group,
            consumer: &self.consumer,
            count: self.count,
            limits: self.limits,
            no_ack: self.no_ack,
            claim: self.claim,
        };
        let start = out.len();
        let db = Database::new(db, self.db.0);
        let result = spec.atomic(
            &db,
            self.keys
                .iter()
                .zip(eligible)
                .map(|((key, _), yes)| (key.as_slice(), b">".as_slice(), yes)),
            !timed,
            out,
            version,
        );
        match result {
            Ok((false, delay)) => {
                self.claim_deadline =
                    delay.and_then(|ms| now.checked_add(Duration::from_millis(ms)));
                out.truncate(start);
                Ok(false)
            }
            Ok((true, _)) => Ok(true),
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
            if let Some(waiters) = state.keys.get_mut(key) {
                let groups = &mut waiters.queues;
                if self.plain.is_some() {
                    waiters.readers.retain(|w| w.id != self.id);
                } else if let Some(queue) = groups.get_mut(self.group.as_slice()) {
                    let was_head = queue.front().is_some_and(|w| w.id == self.id);
                    queue.retain(|w| w.id != self.id);
                    if queue.is_empty() {
                        groups.remove(self.group.as_slice());
                    } else if was_head {
                        queue.front().unwrap().ready();
                    }
                }
                if groups.is_empty() && waiters.readers.is_empty() {
                    state.keys.remove(key);
                }
            }
        }
        state.registrations -= 1;
        state.bytes -= self.bytes;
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
