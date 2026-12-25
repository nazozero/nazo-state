//! Readiness handoff for blocked list consumers. No worker is parked on a
//! database key: registrations live independently of the socket event loop.
use crate::{
    commands::{Adapter, NativeExecution, ReplyLimits},
    engine::Engine,
    pipeline::{Rows, Staged},
    resp::{self, Args},
    resp_codec::RespVersion,
    session::Wake,
    transaction::AtomicRows,
};
use nazo_state::{
    Codec, DatabaseId, KeyWatch,
    native::{LongDouble, Native, ZMoveCondition, ZMoveSelection},
};
use std::{
    collections::{BTreeMap, VecDeque},
    io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Broker {
    active: AtomicBool,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    next: u64,
    registrations: usize,
    queues: BTreeMap<Vec<u8>, KeyQueue>,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    List,
    Sorted,
}

struct KeyQueue {
    waiters: VecDeque<Waiter>,
    pulse: Arc<dyn Fn() + Send + Sync>,
}
impl KeyQueue {
    fn new(broker: &Arc<Broker>, physical: Vec<u8>) -> Self {
        let weak = Arc::downgrade(broker);
        Self {
            waiters: VecDeque::new(),
            pulse: Arc::new(move || {
                if let Some(broker) = weak.upgrade() {
                    broker.pushed_physical(&physical);
                }
            }),
        }
    }
}
struct Waiter {
    kind: Kind,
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
    watches: Vec<KeyWatch>,
    attempted: bool,
    broker: Arc<Broker>,
    id: u64,
    // Preserve the request order while indexing each physical key only once.
    keys: Vec<(Vec<u8>, Vec<u8>)>,
    database: DatabaseId,
    pub(super) deadline: Option<Instant>,
    action: Action,
}

enum Action {
    SortedPop {
        max: bool,
        count: usize,
        flat: bool,
    },
    SortedMove {
        dst: Vec<u8>,
        max: bool,
        count: usize,
    },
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
        blocking: bool,
    },
}

#[derive(Clone, Copy)]
struct MoveBatch {
    count: usize,
    exact: bool,
    bulk: bool,
}

enum Values {
    Scored(Vec<(Vec<u8>, f64)>),
    One(Vec<u8>),
    Many(Vec<Vec<u8>>),
}

impl Action {
    fn single_left(&self) -> bool {
        match self {
            Self::Pop { left } => *left,
            Self::Move { from_left, .. } => *from_left,
            _ => unreachable!(),
        }
    }
}

pub(super) fn is_command(word: &[u8]) -> bool {
    [
        b"BLPOP".as_slice(),
        b"BRPOP",
        b"LMPOP",
        b"BLMPOP",
        b"LMOVE",
        b"BLMOVE",
        b"LMOVEM",
        b"BLMOVEM",
        b"RPOPLPUSH",
        b"BRPOPLPUSH",
        b"BZPOPMIN",
        b"BZPOPMAX",
        b"BZMPOP",
        b"BZMOVE",
    ]
    .iter()
    .any(|name| word.eq_ignore_ascii_case(name))
}

pub(super) fn is_immediate_move(word: &[u8]) -> bool {
    [b"LMOVE".as_slice(), b"LMOVEM", b"RPOPLPUSH", b"LMPOP"]
        .iter()
        .any(|name| word.eq_ignore_ascii_case(name))
}

/// Atomic callers execute the same operation without parking.
/// Their enclosing command dispatcher owns diagnostics and replication effects.
pub(super) fn execute_immediate(
    db: &impl Engine,
    args: Args<'_>,
    version: RespVersion,
    out: &mut Vec<u8>,
    exec: NativeExecution<'_, impl crate::commands::CommandBudget>,
) -> io::Result<bool> {
    if !is_command(args.at(0)) {
        return Ok(false);
    }
    if !valid_arity(args) {
        resp::wrong_arity(out, args.at(0));
    } else {
        match Operation::parse(args) {
            Ok(operation) => operation.apply_engine(db, args, version, out, exec)?,
            Err(error) => resp::error(out, error),
        }
    }
    Ok(true)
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
            let minimum = if word.eq_ignore_ascii_case(b"LMPOP") {
                4
            } else if [b"BLMPOP".as_slice(), b"BZMPOP", b"LMOVEM", b"BZMOVE"]
                .iter()
                .any(|name| word.eq_ignore_ascii_case(name))
            {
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

fn positive(word: &[u8], message: &'static str) -> Result<usize, &'static str> {
    nazo_state::DecimalI64::decode(word)
        .ok()
        .filter(|number| *number > 0)
        .and_then(|number| usize::try_from(number).ok())
        .ok_or(message)
}
fn sorted_side(word: &[u8]) -> Result<bool, &'static str> {
    if word.eq_ignore_ascii_case(b"MIN") {
        Ok(false)
    } else if word.eq_ignore_ascii_case(b"MAX") {
        Ok(true)
    } else {
        Err("-ERR syntax error")
    }
}
fn take(args: Args<'_>, at: usize) -> Result<usize, &'static str> {
    if at == args.len() {
        return Ok(1);
    }
    if at + 2 != args.len() || !args.at(at).eq_ignore_ascii_case(b"COUNT") {
        return Err("-ERR syntax error");
    }
    positive(args.at(at + 1), "-ERR count should be greater than 0")
}
fn timeout(raw: &[u8]) -> Result<Option<Instant>, &'static str> {
    let seconds =
        LongDouble::parse(raw).map_err(|_| "-ERR timeout is not a float or out of range")?;
    let milliseconds = seconds.times(LongDouble::from_f64(1000.));
    let value = milliseconds
        .ceil_integer()
        .ok_or(if seconds < LongDouble::ZERO {
            "-ERR timeout is negative"
        } else {
            "-ERR timeout is out of range"
        })?;
    if value < 0 {
        return Err("-ERR timeout is negative");
    }
    if value == 0 {
        return Ok(None);
    }
    Instant::now()
        .checked_add(Duration::from_millis(value as u64))
        .map(Some)
        .ok_or("-ERR timeout is out of range")
}

impl Broker {
    pub(super) fn pushed_physical(&self, key: &[u8]) {
        if self.active.load(Ordering::Acquire)
            && let Some(queue) = self.state.lock().unwrap().queues.get(key)
        {
            wake_eligible(&queue.waiters);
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
    let mut minimum = [usize::MAX; 2];
    for waiter in queue {
        let slot = usize::from(waiter.kind == Kind::Sorted);
        if waiter.minimum < minimum[slot] {
            waiter.ready();
            minimum[slot] = waiter.minimum;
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
        if !valid_arity(args) {
            return Err("-ERR wrong number of arguments");
        }
        if word.eq_ignore_ascii_case(b"BZMOVE") {
            let max = sorted_side(args.at(3))?;
            let deadline = timeout(args.at(4))?;
            let count = take(args, 5)?;
            return Ok(Self {
                first: 1,
                count: 1,
                deadline,
                action: Action::SortedMove {
                    dst: args.at(2).to_vec(),
                    max,
                    count,
                },
            });
        }
        let (first, count, timeout_at, action) = if word.eq_ignore_ascii_case(b"BLMPOP")
            || word.eq_ignore_ascii_case(b"LMPOP")
            || word.eq_ignore_ascii_case(b"BZMPOP")
        {
            let blocking = !word.eq_ignore_ascii_case(b"LMPOP");
            let number = 1 + usize::from(blocking);
            let keys = positive(args.at(number), "-ERR numkeys should be greater than 0")?;
            if keys >= n - number - 1 {
                return Err("-ERR syntax error");
            }
            let position = number + keys + 1;
            let sorted = word.eq_ignore_ascii_case(b"BZMPOP");
            let direction = if sorted {
                sorted_side(args.at(position))?
            } else {
                side(args.at(position))?
            };
            let count = take(args, position + 1)?;
            let action = if sorted {
                Action::SortedPop {
                    max: direction,
                    count,
                    flat: false,
                }
            } else {
                Action::MultiPop {
                    left: direction,
                    count,
                }
            };
            (number + 1, keys, blocking.then_some(1), action)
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
                return Err("-ERR syntax error");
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
                    count: positive(args.at(base + 1), "-ERR count should be greater than 0")?,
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
                    dst: args.at(2).to_vec(),
                    from_left,
                    to_left,
                    batch,
                    blocking,
                },
            )
        } else {
            let action = if word.eq_ignore_ascii_case(b"BZPOPMIN")
                || word.eq_ignore_ascii_case(b"BZPOPMAX")
            {
                Action::SortedPop {
                    max: word.eq_ignore_ascii_case(b"BZPOPMAX"),
                    count: 1,
                    flat: true,
                }
            } else {
                Action::Pop {
                    left: word.eq_ignore_ascii_case(b"BLPOP"),
                }
            };
            (1, n - 2, Some(n - 1), action)
        };
        let deadline = timeout(timeout_at.map_or(b"0", |at| args.at(at)))?;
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
        let mut keys: Vec<_> = self.declare(args).collect();
        keys.sort_unstable();
        keys.dedup();
        let capture = nazo_state::AccessNoTouch::enter();
        let result = database.with_keys(&keys, |physical| {
            db.commit_lookup(physical, |original, expired| {
                drop(capture);
                let mut rows =
                    AtomicRows::new(original, Instant::now()).with_observed_expiry(expired);
                let hit = self.action.apply(
                    &keys,
                    original,
                    &mut rows,
                    self.sources(args).map(|key| (key, usize::MAX)),
                    (false, crate::commands::ServiceBudget),
                    (db.memory_view(), db.lazy_expiry_enabled()),
                );
                if hit.is_err() {
                    rows.retain_expiry();
                }
                Ok((rows.changes, hit))
            })
        });
        match result.and_then(|hit| hit) {
            Ok(Some((key, values))) => {
                self.action.reply(key, &values, v, out);
                if let Some(dst) = self.action.destination().filter(|dst| *dst != key) {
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
        (at, memory, lazy_expiry): (Instant, Option<&dyn nazo_state::MemoryIntrospection>, bool),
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
        for &(_, index) in &local {
            rows.track_access(index, memory)?;
        }
        let original: Vec<_> = local.iter().map(|x| rows.entry(x.1)).collect();
        let mut draft = AtomicRows::new(&original, at)
            .with_observed_expiry(&|index| lazy_expiry && rows.expired(local[index].1));
        let result = self.action.apply(
            &refs,
            &original,
            &mut draft,
            self.sources(args).map(|key| (key, usize::MAX)),
            (false, crate::commands::ServiceBudget),
            (memory, lazy_expiry),
        );
        if result.is_err() {
            draft.retain_expiry();
        }
        let reclaimed = draft.reclaimed_expiries();
        let changes = draft.finish_edits();
        drop(draft);
        for index in reclaimed {
            rows.reclaim(local[index].1)?;
        }
        for ((_, index), change) in local.into_iter().zip(changes) {
            rows.apply_edit(index, change)?;
        }
        match result {
            Ok(hit) => {
                if let Some((key, values)) = hit {
                    self.action.reply(key, &values, v, out);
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
        #[cfg(feature = "replication")]
        let effects =
            crate::replication::effects::Command::begin(db, db.replication_database(), args);
        #[cfg(feature = "replication")]
        let reply_start = out.len();
        self.apply_engine(
            db,
            args,
            version,
            out,
            NativeExecution {
                budget: crate::commands::ServiceBudget,
                sink: None,
            },
        )?;
        #[cfg(feature = "replication")]
        effects.finish(db, db.replication_database(), args, &out[reply_start..]);
        Ok(())
    }

    fn apply_engine(
        &self,
        db: &impl Engine,
        args: Args<'_>,
        version: RespVersion,
        out: &mut Vec<u8>,
        mut exec: NativeExecution<'_, impl crate::commands::CommandBudget>,
    ) -> io::Result<()> {
        let budget = exec.budget;
        let mut keys = self.declare(args).collect::<Vec<_>>();
        keys.sort_unstable();
        keys.dedup();
        let capture = nazo_state::AccessNoTouch::enter();
        let result = db.commit_lookup(&keys, |original, expired| {
            drop(capture);
            let mut rows =
                AtomicRows::new(original, db.command_time()).with_observed_expiry(expired);
            let hit = self
                .action
                .apply(
                    &keys,
                    original,
                    &mut rows,
                    self.sources(args).map(|key| (key, usize::MAX)),
                    (false, budget),
                    (db.memory_view(), db.lazy_expiry_enabled()),
                )
                .and_then(|hit| {
                    if let Some(limits) = budget.reply_limits()
                        && let Some((key, values)) = &hit
                    {
                        self.action.check_reply(key, values, version, limits)?;
                    }
                    Ok(hit)
                });
            if hit.is_err() {
                rows.retain_expiry();
            }
            Ok((rows.changes, hit))
        });
        match result.and_then(|hit| hit) {
            Ok(Some((key, values))) => {
                self.action.reply_with(key, values, version, out, &mut exec);
                if let Some(destination) = self.action.destination().filter(|target| *target != key)
                {
                    db.list_pushed(destination);
                }
            }
            Ok(None) => {
                #[cfg(feature = "lua")]
                if let Some(emit) = exec.sink.as_deref_mut() {
                    emit(out, crate::engine::ReadReply::Null);
                    return Ok(());
                }
                self.action.immediate_empty(version, out);
            }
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
        let mut state = broker.state.lock().unwrap();
        state.registrations += 1;
        let id = state.next;
        state.next += 1;
        for (_, key) in &keys {
            state
                .queues
                .entry(key.clone())
                .or_insert_with(|| KeyQueue::new(broker, key.clone()))
                .waiters
                .push_back(Waiter {
                    kind: action.kind(),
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
            watches: Vec::new(),
            attempted: false,
            keys,
            database,
            deadline,
            action,
        })
    }

    fn arm(&mut self, db: &impl Engine, now: Instant) -> io::Result<()> {
        if !self.watches.is_empty() && self.watches.iter().all(|watch| watch.unchanged_at(now)) {
            return Ok(());
        }
        let mut keys: Vec<_> = self
            .keys
            .iter()
            .map(|(_, physical)| physical.as_slice())
            .collect();
        keys.sort_unstable();
        let pulses: Vec<_> = {
            let state = self.broker.state.lock().unwrap();
            keys.iter()
                .map(|key| state.queues[*key].pulse.clone())
                .collect()
        };
        self.watches = crate::engine::arm_watches(db, &keys, &pulses)?;
        Ok(())
    }

    fn timeout_reply(version: RespVersion, out: &mut Vec<u8>) {
        out.extend_from_slice(if version == RespVersion::Resp2 {
            b"*-1\r\n"
        } else {
            b"_\r\n"
        });
    }

    pub(super) fn poll(
        &mut self,
        db: &impl Engine,
        v: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        let now = Instant::now();
        let parked = self.attempted;
        self.attempted = true;
        if parked && self.deadline.is_some_and(|at| at <= now) {
            Self::timeout_reply(v, out);
            return Ok(true);
        }
        // Readiness subscriptions and declared-key capture are bookkeeping,
        // not additional client observations of the source keys.
        let capture = nazo_state::AccessNoTouch::enter();
        self.arm(db, now)?;
        let mut eligible = Vec::new();
        {
            let state = self.broker.state.lock().unwrap();
            for (logical, key) in &self.keys {
                let mut prior = usize::MAX;
                for waiter in &state.queues[key].waiters {
                    if waiter.kind != self.action.kind() {
                        continue;
                    }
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
        if let Some(dst) = self.action.destination() {
            keys.push(dst);
        }
        keys.sort_unstable();
        keys.dedup();
        let result = self.database.with_keys(&keys, |physical| {
            db.commit_lookup(physical, |original, expired| {
                drop(capture);
                let mut rows =
                    AtomicRows::new(original, Instant::now()).with_observed_expiry(expired);
                let hit = self.action.apply(
                    &keys,
                    original,
                    &mut rows,
                    eligible,
                    (parked, crate::commands::ServiceBudget),
                    (db.memory_view(), db.lazy_expiry_enabled()),
                );
                if hit.is_err() {
                    rows.retain_expiry();
                }
                Ok((rows.changes, hit))
            })
        });
        match result.and_then(|hit| hit) {
            Ok(Some((key, values))) => {
                self.action.reply(key, &values, v, out);
                if let Some(dst) = self.action.destination().filter(|dst| *dst != key) {
                    self.broker.pushed(self.database, dst);
                }
                Ok(true)
            }
            Ok(None) if self.deadline.is_some_and(|at| at <= Instant::now()) => {
                // A direct blocking command times out as a null array even
                // when its first lookup used the entire timeout budget.
                Self::timeout_reply(v, out);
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
    fn kind(&self) -> Kind {
        match self {
            Self::SortedMove { .. } | Self::SortedPop { .. } => Kind::Sorted,
            _ => Kind::List,
        }
    }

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
            Self::Move { dst, .. } | Self::SortedMove { dst, .. } => Some(dst),
            _ => None,
        }
    }

    fn apply<'a>(
        &self,
        keys: &[&[u8]],
        original: &[Option<nazo_state::EntryRef<'_, [u8]>>],
        rows: &mut AtomicRows<'_>,
        eligible: impl IntoIterator<Item = (&'a [u8], usize)>,
        (parked, budget): (bool, impl crate::commands::CommandBudget),
        (memory, lazy_expiry): (Option<&dyn nazo_state::MemoryIntrospection>, bool),
    ) -> io::Result<Option<(&'a [u8], Values)>> {
        let limits = budget.reply_limits();
        let max_bulk = limits.map_or(resp::MAX_BULK, |limits| {
            resp::MAX_BULK.min(limits.value_bytes)
        });
        let max_frame = limits.map_or(resp::MAX_FRAME, |limits| {
            resp::MAX_FRAME.min(limits.frame_bytes)
        });
        let checked_count = |length: usize, wanted: usize, scores: bool| {
            let (overhead, stride) = match self {
                Self::Move { .. } => (1, 1),
                Self::SortedMove { .. } => (1, 3),
                Self::SortedPop { flat: true, .. } => (2, 2),
                Self::SortedPop { .. } => (3, 3),
                _ => (3, 1),
            };
            debug_assert_eq!(scores, stride > 1);
            if limits.is_some_and(|limits| {
                length.min(wanted) > limits.nodes.saturating_sub(overhead) / stride
            }) {
                Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "ERR command reply exceeds budget",
                ))
            } else {
                Ok(())
            }
        };
        let staged = Staged::new(keys, rows)
            .with_memory_view(memory)
            .with_lazy_expiry(lazy_expiry);
        let api = Native::new(Adapter::new(&staged));
        for (key, prior) in eligible {
            if parked {
                let entry = original[keys.binary_search(&key).unwrap()];
                let expected = if self.kind() == Kind::Sorted {
                    "zset"
                } else {
                    "list"
                };
                if entry.is_some_and(|entry| {
                    nazo_state::native::value_type(entry.value).ok() != Some(expected)
                }) {
                    continue;
                }
            }
            if prior != usize::MAX {
                let length = if self.kind() == Kind::Sorted {
                    api.zcard(key)
                } else {
                    api.llen(key)
                };
                if !length.is_ok_and(|len| len < prior) {
                    continue;
                }
            }
            if let Self::SortedPop { max, count, .. } = self {
                let (overhead, stride) = if self.flat_scores() { (2, 2) } else { (3, 3) };
                let max_results = limits.map_or(usize::MAX, |limits| {
                    limits.nodes.saturating_sub(overhead) / stride
                });
                if let Some((_, values)) =
                    api.zmpop_projected(&[key], *count, *max, max_results, Ok)?
                {
                    return Ok(Some((key, Values::Scored(values))));
                }
                continue;
            }
            if let Self::SortedMove { dst, max, count } = self {
                let length = api.zcard(key)?;
                if length == 0 {
                    continue;
                }
                checked_count(length, *count, true)?;
                let values = api.zmove_projected(
                    key,
                    dst,
                    ZMoveSelection::Rank {
                        reverse: *max,
                        count: *count,
                    },
                    ZMoveCondition::Always,
                    (
                        limits.map_or(usize::MAX, |limits| limits.nodes.saturating_sub(1) / 3),
                        budget.collection_work().unwrap_or(usize::MAX),
                    ),
                    Ok,
                )?;
                if !values.is_empty() {
                    return Ok(Some((key, Values::Scored(values))));
                }
                continue;
            }
            if let Action::Move {
                dst,
                from_left,
                to_left,
                batch,
                blocking,
            } = self
            {
                let length = api.llen(key)?;
                let wanted = batch.map_or(1, |batch| batch.count);
                if length == 0 || batch.is_some_and(|batch| batch.exact && length < wanted) {
                    continue;
                }
                checked_count(length, wanted, false)?;
                // Blocking moves first test readiness, then execute the normal
                // move. These are real key lookups, including LFU observations.
                if *blocking {
                    api.llen(key)?;
                }
                api.llen(dst)?;
                let same_key = dst.as_slice() == key;
                let metadata = if same_key {
                    staged.routing_entry(key, staged.command_time(), |entry| {
                        entry.map(|entry| {
                            (
                                entry.expires_at,
                                entry.no_evict,
                                entry
                                    .access
                                    .map_or(entry.access_word, |access| access.word()),
                            )
                        })
                    })?
                } else {
                    None
                };
                // The logical lookups above already account for this command.
                // Internal removal/reinsertion must not reset the surviving
                // object's TTL, protection, or access counter when it empties.
                let internal = nazo_state::AccessNoTouch::enter();
                let mut values =
                    api.lmpop_bounded(key, *from_left, wanted, max_bulk, max_frame - 32)?;
                if let Some(batch) = batch
                    && if batch.bulk { !from_left } else { *to_left }
                {
                    values.reverse();
                }
                let mut refs: Vec<_> = values.iter().map(Vec::as_slice).collect();
                if *to_left {
                    refs.reverse();
                    api.lpush(dst, &refs)?;
                } else {
                    api.rpush(dst, &refs)?;
                }
                drop(internal);
                if let Some((expires_at, no_evict, word)) = metadata {
                    let index = keys.binary_search(&key).unwrap();
                    rows.metadata(index, expires_at, no_evict)?;
                    let word = if memory.is_some_and(|memory| {
                        memory.access_config().mode == nazo_state::AccessMode::Lfu
                    }) {
                        word
                    } else {
                        nazo_state::AccessConfig::modified_word(word)
                    };
                    rows.set_access(index, nazo_state::AccessMetadata::Word(word))?;
                }
                return Ok(Some((
                    key,
                    if batch.is_some() {
                        Values::Many(values)
                    } else {
                        Values::One(values.pop().expect("a successful move has a live source"))
                    },
                )));
            }
            let max = max_bulk.min(max_frame.saturating_sub(key.len().saturating_add(64)));
            if let Action::MultiPop { count, left } = *self {
                if limits.is_some() {
                    checked_count(api.llen(key)?, count, false)?;
                }
                let budget = max_frame.saturating_sub(key.len().saturating_add(64));
                let values = api.lmpop_bounded(key, left, count, max_bulk, budget)?;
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
                Ok(Some(value)) => return Ok(Some((key, Values::One(value)))),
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

    fn list_key<'a>(&self, key: &'a [u8]) -> Option<&'a [u8]> {
        matches!(self, Action::MultiPop { .. }).then_some(key)
    }
    fn score_key<'a>(&self, key: &'a [u8]) -> Option<&'a [u8]> {
        matches!(self, Action::SortedPop { .. }).then_some(key)
    }
    fn flat_scores(&self) -> bool {
        matches!(self, Self::SortedPop { flat: true, .. })
    }

    fn check_reply(
        &self,
        key: &[u8],
        values: &Values,
        version: RespVersion,
        limits: ReplyLimits,
    ) -> io::Result<()> {
        use crate::engine::selection::{SelectionRows, selection_bound};
        let bound = match values {
            Values::Scored(values) => selection_bound(
                self.score_key(key),
                SelectionRows::Scores {
                    values,
                    flat: self.flat_scores(),
                },
                version,
                limits,
            ),
            Values::Many(values) => selection_bound(
                self.list_key(key),
                SelectionRows::Items(values),
                version,
                limits,
            ),
            Values::One(value) if matches!(self, Action::Move { .. }) => {
                (value.len() <= limits.value_bytes).then_some(value.len() + 24)
            }
            Values::One(value) => {
                resp::array_size_version(&[Some(key), Some(value.as_slice())], version)
                    .ok()
                    .filter(|_| {
                        key.len() <= limits.value_bytes && value.len() <= limits.value_bytes
                    })
            }
        };
        if bound.is_none_or(|size| size > limits.frame_bytes) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "ERR command reply exceeds budget",
            ));
        }
        Ok(())
    }

    fn reply_with(
        &self,
        key: &[u8],
        values: Values,
        version: RespVersion,
        out: &mut Vec<u8>,
        exec: &mut NativeExecution<'_, impl crate::commands::CommandBudget>,
    ) {
        #[cfg(feature = "lua")]
        if let Some(emit) = exec.sink.as_deref_mut() {
            use crate::engine::{ReadReply, SelectionPage, selection::OwnedSelection};
            match values {
                Values::One(value) => {
                    if matches!(self, Action::Move { .. }) {
                        emit(
                            out,
                            ReadReply::Value {
                                bytes: Some(&value),
                                detached: false,
                            },
                        );
                    } else {
                        emit(out, ReadReply::Array(&[Some(key), Some(&value)]));
                    }
                }
                Values::Many(values) => {
                    let mut page = SelectionPage {
                        key: self.list_key(key),
                        rows: OwnedSelection::Items(values),
                    };
                    emit(out, ReadReply::Selection(&mut page));
                }
                Values::Scored(values) => {
                    let mut page = SelectionPage {
                        key: self.score_key(key),
                        rows: OwnedSelection::Scores {
                            values,
                            flat: self.flat_scores(),
                        },
                    };
                    emit(out, ReadReply::Selection(&mut page));
                }
            }
            return;
        }
        let _ = exec;
        self.reply(key, &values, version, out);
    }

    fn reply(&self, key: &[u8], values: &Values, ver: RespVersion, out: &mut Vec<u8>) {
        use crate::engine::selection::{SelectionRows, write_selection};
        match values {
            Values::Scored(values) => write_selection(
                out,
                self.score_key(key),
                SelectionRows::Scores {
                    values,
                    flat: self.flat_scores(),
                },
                ver,
            ),
            Values::Many(values) => {
                write_selection(out, self.list_key(key), SelectionRows::Items(values), ver)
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
        crate::commands::native_error(out, &e);
    }
    Ok(())
}

impl Drop for Block {
    fn drop(&mut self) {
        let mut state = self.broker.state.lock().unwrap();
        for (_, key) in &self.keys {
            if let Some(queue) = state.queues.get_mut(key) {
                queue.waiters.retain(|w| w.id != self.id);
                if queue.waiters.is_empty() {
                    state.queues.remove(key);
                } else {
                    wake_eligible(&queue.waiters);
                }
            }
        }
        state.registrations -= 1;
        if state.queues.is_empty() {
            self.broker.active.store(false, Ordering::Release);
        }
    }
}

#[cfg(test)]
#[path = "../tests/unit/blocking_list.rs"]
mod tests;
