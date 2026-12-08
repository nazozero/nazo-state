//! Readiness handoff for blocked list consumers. No worker is parked on a
//! database key: registrations live independently of the socket event loop.
use crate::{
    commands::Adapter,
    engine::Engine,
    pipeline::Staged,
    resp::{self, Args},
    resp_codec::RespVersion,
    session::Wake,
    transaction::AtomicRows,
};
use nazo_state::{Change, DatabaseId, native::Native};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

const MAX_KEYS: usize = 16;
const MAX_KEY: usize = 4096;
const MAX_WAITERS: usize = 4096;
const MAX_WAIT_BYTES: usize = 16 * 1024 * 1024;

#[derive(Default)]
pub(super) struct Broker {
    active: AtomicBool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    next: u64,
    registrations: usize,
    bytes: usize,
    queues: BTreeMap<Vec<u8>, VecDeque<Waiter>>,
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

pub(super) struct Request {
    keys: Vec<(Vec<u8>, Vec<u8>)>,
    database: DatabaseId,
    deadline: Option<Instant>,
    action: Action,
}

pub(super) struct Block {
    broker: Arc<Broker>,
    id: u64,
    bytes: usize,
    // Preserve the request order while indexing each physical key only once.
    keys: Vec<(Vec<u8>, Vec<u8>)>,
    database: DatabaseId,
    pub(super) deadline: Option<Instant>,
    action: Action,
}

enum Action {
    Pop {
        left: bool,
    },
    MultiPop {
        left: bool,
        count: usize,
    },
    Move {
        dst: Vec<u8>,
        from_left: bool,
        to_left: bool,
    },
}

enum Values {
    One(Vec<u8>),
    Many(Vec<Vec<u8>>),
}

impl Action {
    fn single_left(&self) -> bool {
        match self {
            Self::Pop { left } => *left,
            Self::Move { from_left, .. } => *from_left,
            Self::MultiPop { .. } => unreachable!(),
        }
    }
}

pub(super) fn is_command(word: &[u8]) -> bool {
    match word.len() {
        5 => word.eq_ignore_ascii_case(b"BLPOP") || word.eq_ignore_ascii_case(b"BRPOP"),
        6 => word.eq_ignore_ascii_case(b"BLMOVE") || word.eq_ignore_ascii_case(b"BLMPOP"),
        10 => word.eq_ignore_ascii_case(b"BRPOPLPUSH"),
        _ => false,
    }
}

fn side(word: &[u8]) -> Result<bool, &'static str> {
    if word.eq_ignore_ascii_case(b"LEFT") {
        Ok(true)
    } else if word.eq_ignore_ascii_case(b"RIGHT") {
        Ok(false)
    } else {
        Err("-ERR syntax error")
    }
}

fn positive(word: &[u8], max: usize) -> Result<usize, &'static str> {
    std::str::from_utf8(word)
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|n| (1..=max).contains(n))
        .ok_or("-ERR list key or count outside service range")
}

impl Broker {
    pub(super) fn pushed(&self, db: DatabaseId, key: &[u8]) {
        if self.active.load(Ordering::Acquire) {
            db.with_key(key, |k| {
                if let Some(first) = self
                    .state
                    .lock()
                    .unwrap()
                    .queues
                    .get(k)
                    .and_then(|q| q.front())
                {
                    first.ready();
                }
            });
        }
    }
}

impl Request {
    pub(super) fn parse(db: DatabaseId, args: Args<'_>) -> Result<Self, &'static str> {
        let word = args.at(0);
        let n = args.len();
        let arity = "-ERR wrong number of arguments";
        let (first, count, timeout_at, action) = if word.eq_ignore_ascii_case(b"BLMPOP") {
            if n < 5 {
                return Err(arity);
            }
            let keys = positive(args.at(2), MAX_KEYS)?;
            let option_at = 4 + keys;
            let count = if n == option_at {
                1
            } else if n == option_at + 2 && args.at(option_at).eq_ignore_ascii_case(b"COUNT") {
                positive(args.at(option_at + 1), 256)?
            } else {
                return Err("-ERR syntax error");
            };
            (
                3,
                keys,
                1,
                Action::MultiPop {
                    left: side(args.at(3 + keys))?,
                    count,
                },
            )
        } else if word.eq_ignore_ascii_case(b"BLMOVE") || word.eq_ignore_ascii_case(b"BRPOPLPUSH") {
            let legacy = word.eq_ignore_ascii_case(b"BRPOPLPUSH");
            if n != if legacy { 4 } else { 6 } {
                return Err(arity);
            }
            let dst = args.at(2);
            if dst.len() > MAX_KEY {
                return Err("-ERR blocking list key too large");
            }
            let (from_left, to_left) = if legacy {
                (false, true)
            } else {
                (side(args.at(3))?, side(args.at(4))?)
            };
            (
                1,
                1,
                n - 1,
                Action::Move {
                    dst: dst.to_vec(),
                    from_left,
                    to_left,
                },
            )
        } else {
            if !(3..=MAX_KEYS + 2).contains(&n) {
                return Err("-ERR expected 1 to 16 keys and a timeout");
            }
            (
                1,
                n - 2,
                n - 1,
                Action::Pop {
                    left: word.eq_ignore_ascii_case(b"BLPOP"),
                },
            )
        };
        let seconds = std::str::from_utf8(args.at(timeout_at))
            .ok()
            .and_then(|s| s.parse::<f64>().ok())
            .ok_or("-ERR timeout is not a finite nonnegative number")?;
        let timeout = Duration::try_from_secs_f64(seconds)
            .map_err(|_| "-ERR timeout is not a finite nonnegative number")?;
        let deadline = if seconds == 0.0 {
            None
        } else {
            Some(
                Instant::now()
                    .checked_add(timeout.max(Duration::from_nanos(1)))
                    .ok_or("-ERR timeout exceeds service range")?,
            )
        };
        let mut keys = Vec::new();
        for key in args.tail(first).take(count) {
            if key.len() > MAX_KEY {
                return Err("-ERR blocking list key too large");
            }
            if !keys.iter().any(|(logical, _)| logical == key) {
                keys.push((key.to_vec(), db.with_key(key, <[u8]>::to_vec)));
            }
        }
        Ok(Self {
            keys,
            deadline,
            database: db,
            action,
        })
    }
}

impl Block {
    pub(super) fn register(
        broker: &Arc<Broker>,
        wake: Arc<Wake>,
        slot: usize,
        request: Request,
    ) -> Result<Self, &'static str> {
        let Request {
            keys,
            database,
            deadline,
            action,
        } = request;
        // Charge a physical key for each waiter even if its queue already
        // exists. This is a conservative upper bound on resident key bytes.
        let bytes = keys
            .iter()
            .map(|(logical, physical)| logical.len() + 2 * physical.len() + 128)
            .sum::<usize>()
            + match &action {
                Action::Move { dst, .. } => dst.len(),
                _ => 0,
            };
        let mut state = broker.state.lock().unwrap();
        if state.registrations >= MAX_WAITERS || state.bytes + bytes > MAX_WAIT_BYTES {
            return Err("-ERR blocking list wait budget exceeded");
        }
        state.registrations += 1;
        state.bytes += bytes;
        let id = state.next;
        state.next += 1;
        for (_, key) in &keys {
            state
                .queues
                .entry(key.clone())
                .or_default()
                .push_back(Waiter {
                    id,
                    wake: wake.clone(),
                    slot,
                });
        }
        broker.active.store(true, Ordering::Release);
        Ok(Self {
            broker: broker.clone(),
            id,
            bytes,
            keys,
            database,
            deadline,
            action,
        })
    }

    pub(super) fn poll(
        &self,
        db: &impl Engine,
        v: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        let now = Instant::now();
        if self.deadline.is_some_and(|at| at <= now) {
            // Redis emits a null array on a parked list timeout even for
            // move commands whose successful response is a bulk string.
            out.extend_from_slice(if v == RespVersion::Resp2 {
                b"*-1\r\n"
            } else {
                b"_\r\n"
            });
            return Ok(true);
        }
        let mut eligible = Vec::new();
        {
            let state = self.broker.state.lock().unwrap();
            for (logical, key) in &self.keys {
                if state.queues[key]
                    .front()
                    .is_some_and(|head| head.id == self.id)
                {
                    eligible.push(logical.as_slice());
                }
            }
        }
        if eligible.is_empty() {
            return Ok(false);
        }
        // A head cannot be overtaken while it owns its place. Keep sorted
        // declarations separate from the caller's left-to-right priority.
        let mut keys = eligible.clone();
        if let Action::Move { dst, .. } = &self.action {
            keys.push(dst);
        }
        keys.sort_unstable();
        keys.dedup();
        let result = self.database.with_keys(&keys, |physical| {
            db.commit_commands(physical, |original| {
                let mut rows = AtomicRows::new(original, Instant::now());
                let staged = Staged::new(&keys, &mut rows);
                let api = Native::new(Adapter(&staged));
                for key in eligible {
                    let max = resp::MAX_BULK.min(resp::MAX_FRAME - key.len() - 64);
                    if let Action::MultiPop { count, left } = self.action {
                        let budget = resp::MAX_FRAME - key.len() - 64;
                        let values = api.lmpop_bounded(key, left, count, resp::MAX_BULK, budget)?;
                        if !values.is_empty() {
                            return Ok((rows.changes, Some((key, Values::Many(values)))));
                        }
                        continue;
                    }
                    let value = if self.action.single_left() {
                        api.lpop_bounded(key, max)
                    } else {
                        api.rpop_bounded(key, max)
                    };
                    match value {
                        Ok(Some(value)) => {
                            if let Action::Move { dst, to_left, .. } = &self.action {
                                if *to_left {
                                    api.lpush(dst, &[&value])?;
                                } else {
                                    api.rpush(dst, &[&value])?;
                                }
                                if dst.as_slice() == key {
                                    let i = keys.binary_search(&key).unwrap();
                                    if let Change::Put { expires_at, .. } = &mut rows.changes[i] {
                                        *expires_at = original[i].and_then(|e| e.expires_at);
                                    }
                                }
                            }
                            return Ok((rows.changes, Some((key, Values::One(value)))));
                        }
                        Ok(None) => {}
                        Err(e) => return Err(e),
                    }
                }
                Ok((rows.changes, None))
            })
        });
        match result {
            Ok(Some((key, values))) => {
                match values {
                    Values::Many(values) => {
                        out.extend_from_slice(b"*2\r\n");
                        resp::bulk(out, Some(key));
                        let mut header = [0; 24];
                        out.extend_from_slice(resp::numeric_line(
                            &mut header,
                            b'*',
                            values.len() as i64,
                        ));
                        for value in &values {
                            resp::bulk(out, Some(value));
                        }
                    }
                    Values::One(value) => {
                        if let Action::Move { dst, .. } = &self.action {
                            resp::bulk(out, Some(&value));
                            if dst.as_slice() != key {
                                self.broker.pushed(self.database, dst);
                            }
                        } else {
                            out.extend_from_slice(b"*2\r\n");
                            resp::bulk(out, Some(key));
                            resp::bulk(out, Some(&value));
                        }
                    }
                }
                Ok(true)
            }
            Ok(None) => Ok(false),
            Err(e) if e.kind() == io::ErrorKind::InvalidInput => {
                if e.to_string().starts_with("WRONGTYPE ") {
                    resp::error(out, crate::engine::WRONGTYPE);
                } else {
                    resp::error(out, "-ERR blocking list reply exceeds service limit");
                }
                Ok(true)
            }
            Err(e) => Err(e),
        }
    }
}

impl Drop for Block {
    fn drop(&mut self) {
        let mut state = self.broker.state.lock().unwrap();
        for (_, key) in &self.keys {
            if let Some(queue) = state.queues.get_mut(key) {
                let head = queue.front().is_some_and(|head| head.id == self.id);
                queue.retain(|w| w.id != self.id);
                if queue.is_empty() {
                    state.queues.remove(key);
                } else if head {
                    queue.front().unwrap().ready();
                }
            }
        }
        state.registrations -= 1;
        state.bytes -= self.bytes;
        if state.queues.is_empty() {
            self.broker.active.store(false, Ordering::Release);
        }
    }
}
