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

#[derive(Default)]
pub(super) struct Broker {
    state: Mutex<State>,
}

type GroupQueues = BTreeMap<Vec<u8>, VecDeque<Waiter>>;

#[derive(Default)]
struct State {
    next: u64,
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
    db: DatabaseId,
    // Ordered, including duplicates for Redis-compatible response order.
    keys: Vec<(Vec<u8>, Vec<u8>)>,
    unique: Vec<usize>,
    group: Vec<u8>,
    plain: Option<Vec<Vec<u8>>>,
    #[cfg(feature = "timeseries")]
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
    pub(super) fn writes(&self) -> bool {
        self.plain.is_none() && !self.is_series()
    }
    pub(super) fn is_series(&self) -> bool {
        #[cfg(feature = "timeseries")]
        {
            self.series.is_some()
        }
        #[cfg(not(feature = "timeseries"))]
        {
            false
        }
    }
    pub(super) fn timeout_deadline(&self) -> Option<Instant> {
        self.request_deadline
    }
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
            request.streams.keys(),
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

    #[cfg(feature = "timeseries")]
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

        let keys: Vec<_> = stream_keys
            .map(|key| (key.to_vec(), db.with_key(key, <[u8]>::to_vec)))
            .collect();
        // Preserve duplicate stream IDs for replies while subscribing to each
        // physical key once. Watches require keys in physical sort order.
        let mut unique: Vec<_> = (0..keys.len()).collect();
        unique.sort_unstable_by(|&i, &j| keys[i].1.cmp(&keys[j].1));
        unique.dedup_by(|i, j| keys[*i].1 == keys[*j].1);
        let mut state = broker.state.lock().unwrap();
        let id = state.next;
        state.next = state.next.wrapping_add(1);
        for &i in &unique {
            let key = &keys[i].1;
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
            db,
            keys,
            unique,
            group: spec.group.to_vec(),
            plain,
            #[cfg(feature = "timeseries")]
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
        let keys: Vec<_> = self
            .unique
            .iter()
            .map(|&i| self.keys[i].1.as_slice())
            .collect();
        let pulses: Vec<_> = {
            let state = self.broker.state.lock().unwrap();
            keys.iter()
                .map(|&key| state.keys[key].pulse.clone())
                .collect()
        };
        // Never take a store guard with the broker locked. Store publication
        // may hold a shard guard while delivering a pulse to the broker.
        self.watches = crate::engine::arm_watches(db, &keys, &pulses)?;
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

    pub(super) fn timeout(
        &mut self,
        db: &impl Engine,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        self.request_deadline = Some(Instant::now());
        self.poll(db, version, out)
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
        if !self.is_series() && timed && self.request_deadline.is_some_and(|t| t <= now) {
            out.extend_from_slice(crate::resp::nil_array(version));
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
        #[cfg(feature = "timeseries")]
        if let Some(request) = self.series.as_mut() {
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
        let mut eligible = vec![false; self.keys.len()];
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
        for &i in &self.unique {
            let key = &self.keys[i].1;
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
