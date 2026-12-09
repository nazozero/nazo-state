//! Readiness handoff for blocked list consumers. No worker is parked on a
//! database key: registrations live independently of the socket event loop.
use crate::{
    commands::Adapter,
    engine::Engine,
    pipeline::{Rows, Staged},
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
    minimum: usize,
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
        batch: Option<MoveBatch>,
    },
}

#[derive(Clone, Copy)]
struct MoveBatch {
    count: usize,
    exact: bool,
    bulk: bool,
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
        5 => {
            word.eq_ignore_ascii_case(b"BLPOP")
                || word.eq_ignore_ascii_case(b"BRPOP")
                || word.eq_ignore_ascii_case(b"LMOVE")
        }
        6 => {
            word.eq_ignore_ascii_case(b"BLMOVE")
                || word.eq_ignore_ascii_case(b"BLMPOP")
                || word.eq_ignore_ascii_case(b"LMOVEM")
        }
        7 => word.eq_ignore_ascii_case(b"BLMOVEM"),
        9 => word.eq_ignore_ascii_case(b"RPOPLPUSH"),
        10 => word.eq_ignore_ascii_case(b"BRPOPLPUSH"),
        _ => false,
    }
}

pub(super) fn is_immediate_move(word: &[u8]) -> bool {
    word.eq_ignore_ascii_case(b"LMOVE")
        || word.eq_ignore_ascii_case(b"LMOVEM")
        || word.eq_ignore_ascii_case(b"RPOPLPUSH")
}

pub(super) fn valid_arity(args: Args<'_>) -> bool {
    let word = args.at(0);
    let fixed = if word.eq_ignore_ascii_case(b"LMOVE") {
        Some(5)
    } else if word.eq_ignore_ascii_case(b"BLMOVE") {
        Some(6)
    } else if word.eq_ignore_ascii_case(b"RPOPLPUSH") {
        Some(3)
    } else if word.eq_ignore_ascii_case(b"BRPOPLPUSH") {
        Some(4)
    } else {
        None
    };
    fixed.map_or_else(
        || {
            let minimum =
                if word.eq_ignore_ascii_case(b"BLMPOP") || word.eq_ignore_ascii_case(b"LMOVEM") {
                    5
                } else if word.eq_ignore_ascii_case(b"BLMOVEM") {
                    6
                } else {
                    3
                };
            args.len() >= minimum
        },
        |n| args.len() == n,
    )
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
    pub(super) fn pushed_physical(&self, key: &[u8]) {
        if self.active.load(Ordering::Acquire)
            && let Some(queue) = self.state.lock().unwrap().queues.get(key)
        {
            wake_eligible(queue);
        }
    }

    pub(super) fn pushed(&self, db: DatabaseId, key: &[u8]) {
        if self.active.load(Ordering::Acquire) {
            db.with_key(key, |key| self.pushed_physical(key));
        }
    }
}

// A later waiter is only eligible when it needs fewer items than all
// preceding ones. Each awakened connection rechecks those thresholds under
// the atomic store lock; wake order and worker scheduling cannot cause a steal.
fn wake_eligible(queue: &VecDeque<Waiter>) {
    let mut minimum = usize::MAX;
    for waiter in queue {
        if waiter.minimum < minimum {
            waiter.ready();
            minimum = waiter.minimum;
            if minimum == 1 {
                break;
            }
        }
    }
}

/// Validated argument layout, shared by parked requests and immediate EXEC.
pub(super) struct Operation {
    first: usize,
    count: usize,
    deadline: Option<Instant>,
    action: Action,
}

impl Operation {
    pub(super) fn parse(args: Args<'_>) -> Result<Self, &'static str> {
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
                Some(1),
                Action::MultiPop {
                    left: side(args.at(3 + keys))?,
                    count,
                },
            )
        } else if word.eq_ignore_ascii_case(b"BLMOVE")
            || word.eq_ignore_ascii_case(b"BRPOPLPUSH")
            || word.eq_ignore_ascii_case(b"BLMOVEM")
            || is_immediate_move(word)
        {
            let legacy =
                word.eq_ignore_ascii_case(b"BRPOPLPUSH") || word.eq_ignore_ascii_case(b"RPOPLPUSH");
            let multiple =
                word.eq_ignore_ascii_case(b"BLMOVEM") || word.eq_ignore_ascii_case(b"LMOVEM");
            let blocking = !is_immediate_move(word);
            let base = if legacy { 3 } else { 5 } + usize::from(blocking);
            if !(n == base || multiple && n == base + 3) {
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
            let batch = if n == base + 3 {
                let exact = args.at(base).eq_ignore_ascii_case(b"EXACTLY");
                let bulk = args.at(base + 2).eq_ignore_ascii_case(b"BULK");
                if (!exact && !args.at(base).eq_ignore_ascii_case(b"COUNT"))
                    || (!bulk && !args.at(base + 2).eq_ignore_ascii_case(b"OBO"))
                {
                    return Err("-ERR syntax error");
                }
                Some(MoveBatch {
                    count: positive(args.at(base + 1), 256)?,
                    exact,
                    bulk,
                })
            } else {
                multiple.then_some(MoveBatch {
                    count: 1,
                    exact: false,
                    bulk: true,
                })
            };
            (
                1,
                1,
                blocking.then_some(base - 1),
                Action::Move {
                    dst: dst.to_vec(),
                    from_left,
                    to_left,
                    batch,
                },
            )
        } else {
            if !(3..=MAX_KEYS + 2).contains(&n) {
                return Err("-ERR expected 1 to 16 keys and a timeout");
            }
            (
                1,
                n - 2,
                Some(n - 1),
                Action::Pop {
                    left: word.eq_ignore_ascii_case(b"BLPOP"),
                },
            )
        };
        let seconds = std::str::from_utf8(timeout_at.map_or(b"0", |i| args.at(i)))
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
        if args.tail(first).take(count).any(|key| key.len() > MAX_KEY) {
            return Err("-ERR blocking list key too large");
        }
        Ok(Self {
            first,
            count,
            deadline,
            action,
        })
    }

    fn sources<'a>(&self, args: Args<'a>) -> impl Iterator<Item = &'a [u8]> {
        args.tail(self.first).take(self.count)
    }

    pub(super) fn declare<'a>(&'a self, args: Args<'a>) -> impl Iterator<Item = &'a [u8]> {
        self.sources(args).chain(self.action.destination())
    }

    /// Run a nonblocking move using the same declared-key operation as
    /// EXEC and the blocked path, without allocating a wait registration.
    pub(super) fn move_now(
        &self,
        db: &impl Engine,
        database: DatabaseId,
        args: Args<'_>,
        broker: &Broker,
        v: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let Some(dst) = self.action.destination() else {
            unreachable!("validated standalone list move");
        };
        let source = args.at(1);
        let mut keys = [source, dst];
        keys.sort_unstable();
        let keys = &keys[..if source == dst { 1 } else { 2 }];
        let result = database.with_keys(keys, |physical| {
            db.commit_commands(physical, |original| {
                let mut rows = AtomicRows::new(original, Instant::now());
                let hit = self
                    .action
                    .apply(keys, original, &mut rows, [(source, usize::MAX)])?;
                Ok((rows.changes, hit))
            })
        });
        match result {
            Ok(Some((key, values))) => {
                self.action.reply(key, &values, out);
                if dst != key {
                    broker.pushed(database, dst);
                }
            }
            Ok(None) => self.action.immediate_empty(v, out),
            Err(e) => list_error(e, out)?,
        }
        Ok(())
    }

    pub(super) fn immediate(
        &self,
        args: Args<'_>,
        keys: &[&[u8]],
        rows: &mut AtomicRows<'_>,
        at: Instant,
        v: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        // A subcommand error becomes an EXEC array element; it cannot leave
        // behind a partial move. Borrow only its declared rows from the
        // current transaction, then publish successful changes on return.
        let mut local: Vec<_> = self
            .declare(args)
            .map(|key| {
                let index = keys.binary_search(&key).expect("declared list key");
                (key, index)
            })
            .collect();
        local.sort_unstable_by_key(|x| x.1);
        local.dedup_by_key(|x| x.1);
        let refs: Vec<_> = local.iter().map(|x| x.0).collect();
        let original: Vec<_> = local.iter().map(|x| rows.entry(x.1)).collect();
        let mut draft = AtomicRows::new(&original, at);
        let result = self.action.apply(
            &refs,
            &original,
            &mut draft,
            self.sources(args).map(|key| (key, usize::MAX)),
        );
        match result {
            Ok(hit) => {
                for ((_, index), change) in local.into_iter().zip(draft.changes) {
                    match change {
                        nazo_state::TransactionEdit::Value(change) => rows.set(index, change)?,
                        nazo_state::TransactionEdit::Expiration(at) => rows.expire(index, at)?,
                        nazo_state::TransactionEdit::Representation { value, expires_at } => {
                            rows.representation(index, value, expires_at)?;
                        }
                    }
                }
                if let Some((key, values)) = hit {
                    self.action.reply(key, &values, out);
                    if let Some(dst) = self.action.destination().filter(|dst| *dst != key) {
                        rows.list_pushed(keys.binary_search(&dst).expect("declared move target"));
                    }
                } else {
                    self.action.immediate_empty(v, out);
                }
            }
            Err(e) => list_error(e, out)?,
        }
        Ok(())
    }

    pub(super) fn immediate_engine(
        &self,
        db: &impl Engine,
        args: Args<'_>,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        let mut keys = self.declare(args).collect::<Vec<_>>();
        keys.sort_unstable();
        keys.dedup();
        let result = db.commit_commands(&keys, |original| {
            let mut rows = AtomicRows::new(original, db.command_time());
            let hit = self.action.apply(
                &keys,
                original,
                &mut rows,
                self.sources(args).map(|key| (key, usize::MAX)),
            )?;
            Ok((rows.changes, hit))
        });
        match result {
            Ok(Some((key, values))) => {
                self.action.reply(key, &values, out);
                if let Some(destination) = self.action.destination().filter(|target| *target != key)
                {
                    db.list_pushed(destination);
                }
            }
            Ok(None) => self.action.immediate_empty(version, out),
            Err(error) => list_error(error, out)?,
        }
        Ok(())
    }
}

impl Request {
    pub(super) fn parse(db: DatabaseId, args: Args<'_>) -> Result<Self, &'static str> {
        let op = Operation::parse(args)?;
        let mut keys = Vec::new();
        for key in op.sources(args) {
            if !keys.iter().any(|(logical, _)| logical == key) {
                keys.push((key.to_vec(), db.with_key(key, <[u8]>::to_vec)));
            }
        }
        Ok(Self {
            keys,
            deadline: op.deadline,
            database: db,
            action: op.action,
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
                    minimum: action.minimum(),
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
                let mut prior = usize::MAX;
                for waiter in &state.queues[key] {
                    if waiter.id == self.id {
                        if self.action.minimum() < prior {
                            eligible.push((logical.as_slice(), prior));
                        }
                        break;
                    }
                    prior = prior.min(waiter.minimum);
                    if prior == 1 {
                        break;
                    }
                }
            }
        }
        if eligible.is_empty() {
            return Ok(false);
        }
        // Keep sorted declarations separate from the caller's key order.
        let mut keys: Vec<_> = eligible.iter().map(|&(key, _)| key).collect();
        if let Action::Move { dst, .. } = &self.action {
            keys.push(dst);
        }
        keys.sort_unstable();
        keys.dedup();
        let result = self.database.with_keys(&keys, |physical| {
            db.commit_commands(physical, |original| {
                let mut rows = AtomicRows::new(original, Instant::now());
                let hit = self.action.apply(&keys, original, &mut rows, eligible)?;
                Ok((rows.changes, hit))
            })
        });
        match result {
            Ok(Some((key, values))) => {
                self.action.reply(key, &values, out);
                if let Some(dst) = self.action.destination().filter(|dst| *dst != key) {
                    self.broker.pushed(self.database, dst);
                }
                Ok(true)
            }
            Ok(None) => Ok(false),
            Err(e) => {
                list_error(e, out)?;
                Ok(true)
            }
        }
    }
}

impl Action {
    fn minimum(&self) -> usize {
        match self {
            Self::Move {
                batch: Some(batch), ..
            } if batch.exact => batch.count,
            _ => 1,
        }
    }

    fn destination(&self) -> Option<&[u8]> {
        match self {
            Self::Move { dst, .. } => Some(dst),
            _ => None,
        }
    }

    fn apply<'a>(
        &self,
        keys: &[&[u8]],
        original: &[Option<nazo_state::EntryRef<'_, [u8]>>],
        rows: &mut AtomicRows<'_>,
        eligible: impl IntoIterator<Item = (&'a [u8], usize)>,
    ) -> io::Result<Option<(&'a [u8], Values)>> {
        let staged = Staged::new(keys, rows);
        let api = Native::new(Adapter(&staged));
        for (key, prior) in eligible {
            if prior != usize::MAX && !api.llen(key).is_ok_and(|len| len < prior) {
                continue;
            }
            if let Action::Move {
                dst,
                from_left,
                to_left,
                batch: Some(batch),
            } = self
            {
                let n = api.llen(key)?;
                if n == 0 || batch.exact && n < batch.count {
                    continue;
                }
                // Check the target before staging the removal, including
                // when both arguments designate the same key.
                api.llen(dst)?;
                let mut values = api.lmpop_bounded(
                    key,
                    *from_left,
                    batch.count,
                    resp::MAX_BULK,
                    resp::MAX_FRAME - 32,
                )?;
                if if batch.bulk { !from_left } else { *to_left } {
                    values.reverse();
                }
                let mut refs: Vec<_> = values.iter().map(Vec::as_slice).collect();
                if *to_left {
                    refs.reverse();
                    api.lpush(dst, &refs)?;
                } else {
                    api.rpush(dst, &refs)?;
                }
                if dst.as_slice() == key {
                    let i = keys.binary_search(&key).unwrap();
                    if let nazo_state::TransactionEdit::Value(Change::Put { expires_at, .. }) =
                        &mut rows.changes[i]
                    {
                        *expires_at = original[i].and_then(|e| e.expires_at);
                    }
                }
                return Ok(Some((key, Values::Many(values))));
            }
            let max = resp::MAX_BULK.min(resp::MAX_FRAME - key.len() - 64);
            if let Action::MultiPop { count, left } = *self {
                let budget = resp::MAX_FRAME - key.len() - 64;
                let values = api.lmpop_bounded(key, left, count, resp::MAX_BULK, budget)?;
                if !values.is_empty() {
                    return Ok(Some((key, Values::Many(values))));
                }
                continue;
            }
            let value = if self.single_left() {
                api.lpop_bounded(key, max)
            } else {
                api.rpop_bounded(key, max)
            };
            match value {
                Ok(Some(value)) => {
                    if let Action::Move { dst, to_left, .. } = self {
                        if *to_left {
                            api.lpush(dst, &[&value])?;
                        } else {
                            api.rpush(dst, &[&value])?;
                        }
                        if dst.as_slice() == key {
                            let i = keys.binary_search(&key).unwrap();
                            if let nazo_state::TransactionEdit::Value(Change::Put {
                                expires_at,
                                ..
                            }) = &mut rows.changes[i]
                            {
                                *expires_at = original[i].and_then(|e| e.expires_at);
                            }
                        }
                    }
                    return Ok(Some((key, Values::One(value))));
                }
                Ok(None) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(None)
    }

    fn immediate_empty(&self, v: RespVersion, out: &mut Vec<u8>) {
        out.extend_from_slice(match (v, self) {
            (RespVersion::Resp3, _) => b"_\r\n",
            (_, Action::Move { batch: None, .. }) => b"$-1\r\n",
            _ => b"*-1\r\n",
        });
    }

    fn reply(&self, key: &[u8], values: &Values, out: &mut Vec<u8>) {
        match values {
            Values::Many(values) => {
                if matches!(self, Action::MultiPop { .. }) {
                    out.extend_from_slice(b"*2\r\n");
                    resp::bulk(out, Some(key));
                }
                let mut header = [0; 24];
                out.extend_from_slice(resp::numeric_line(&mut header, b'*', values.len() as i64));
                for value in values {
                    resp::bulk(out, Some(value));
                }
            }
            Values::One(value) => {
                if matches!(self, Action::Move { .. }) {
                    resp::bulk(out, Some(value));
                } else {
                    out.extend_from_slice(b"*2\r\n");
                    resp::bulk(out, Some(key));
                    resp::bulk(out, Some(value));
                }
            }
        }
    }
}

fn list_error(e: io::Error, out: &mut Vec<u8>) -> io::Result<()> {
    if e.kind() != io::ErrorKind::InvalidInput {
        return Err(e);
    }
    if e.to_string().starts_with("WRONGTYPE ") {
        resp::error(out, crate::engine::WRONGTYPE);
    } else {
        resp::error(out, "-ERR blocking list reply exceeds service limit");
    }
    Ok(())
}

impl Drop for Block {
    fn drop(&mut self) {
        let mut state = self.broker.state.lock().unwrap();
        for (_, key) in &self.keys {
            if let Some(queue) = state.queues.get_mut(key) {
                let advances = queue.front().is_some_and(|head| head.id == self.id)
                    || self.action.minimum() > 1
                    || queue.front().is_some_and(|head| head.minimum > 1);
                queue.retain(|w| w.id != self.id);
                if queue.is_empty() {
                    state.queues.remove(key);
                } else if advances {
                    wake_eligible(queue);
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
