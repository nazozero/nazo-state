//! Command observations belong to the server instance. The usual path writes
//! one thread-selected counter stripe; slow-log arguments are copied only after
//! the configured duration is reached. No process-global allocator is changed.
pub(crate) mod clock;
mod cpu;
pub(crate) use cpu::{Sample, Window};
mod hotkeys;

use crate::{
    client::{Record, Registry},
    resp::{self, Args},
    resp_codec::RespVersion,
};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Mutex, OnceLock, Weak,
        atomic::{
            AtomicBool, AtomicI64, AtomicU8, AtomicU32, AtomicU64, AtomicUsize,
            Ordering::{Acquire, Relaxed, Release, SeqCst},
        },
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const OBS_TRACKING: u8 = 1 << 0;
const OBS_SLOW_LT_2: u8 = 1 << 1;
const OBS_HOT_ACTIVE: u8 = 1 << 2;
pub(crate) const OBS_CPU_TRACKING: u8 = 1 << 3;

const STRIPES: usize = 16;
const BUCKETS: usize = 32;
static NEXT_STRIPE: AtomicUsize = AtomicUsize::new(0);
static NEXT_STATS_ID: AtomicU64 = AtomicU64::new(1);
thread_local! {
    static STRIPE: usize = NEXT_STRIPE.fetch_add(1, Relaxed) % STRIPES;
    static CONTEXT: RefCell<Option<Context>> = const { RefCell::new(None) };
    static CPU: Cell<Option<cpu::Sample>> = const { Cell::new(None) };
    static ACTIVE: Cell<Option<Active>> = const { Cell::new(None) };
    static FAST_SHARD_ID: Cell<u64> = const { Cell::new(0) };
    static FAST_SHARD_PTR: Cell<*const ThreadShard> = const { Cell::new(std::ptr::null()) };
    static THREAD_SHARDS: RefCell<ThreadShardStore> = const {
        RefCell::new(ThreadShardStore {
            entries: Vec::new(),
        })
    };
}
struct Context {
    record: Arc<Record>,
    // The active client already keeps its registration alive. Only a
    // detached record or a different registry requires a separate owner.
    separate: Option<Arc<Stats>>,
    #[cfg(feature = "cluster")]
    cluster: Option<Arc<crate::cluster::Cluster>>,
}
impl Context {
    fn stats(&self) -> &Stats {
        self.separate
            .as_ref()
            .or_else(|| self.record.registered_stats())
            .expect("observation has an owner")
    }
}
#[derive(Clone, Copy)]
struct Active {
    key: (usize, usize),
    transaction: bool,
    rejected: bool,
    database: Option<u64>,
}
pub(crate) struct Scope {
    previous: Option<Context>,
    cpu: Option<cpu::Sample>,
    active: Option<Active>,
    thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl Drop for Scope {
    fn drop(&mut self) {
        CONTEXT.with(|s| *s.borrow_mut() = self.previous.take());
        CPU.set(self.cpu);
        ACTIVE.set(self.active);
    }
}
pub(crate) fn enter(
    registry: &Registry,
    record: &Arc<Record>,
    #[cfg(feature = "cluster")] cluster: &Option<Arc<crate::cluster::Cluster>>,
) -> Scope {
    let next = Context {
        record: record.clone(),
        separate: (!record
            .registered_stats()
            .is_some_and(|s| Arc::ptr_eq(s, &registry.diagnostics)))
        .then(|| registry.diagnostics.clone()),
        #[cfg(feature = "cluster")]
        cluster: cluster.clone(),
    };
    let cpu = registry
        .diagnostics
        .cpu_tracking
        .load(Relaxed)
        .then(cpu::sample)
        .flatten();
    Scope {
        previous: CONTEXT.replace(Some(next)),
        cpu: CPU.replace(cpu),
        active: ACTIVE.replace(None),
        thread: Default::default(),
    }
}

// A connection is permanently registered with its own runtime. Swap that
// binding with the thread's previous one, including for recursive calls.
pub(super) struct Binding(Option<Context>);
impl Binding {
    pub(super) fn registered(_waiters: &crate::session::Waiters, record: &Arc<Record>) -> Self {
        debug_assert!(
            record
                .registered_stats()
                .is_some_and(|stats| Arc::ptr_eq(stats, &_waiters.clients.diagnostics))
        );
        Self(Some(Context {
            record: record.clone(),
            separate: None,
            #[cfg(feature = "cluster")]
            cluster: _waiters.cluster.clone(),
        }))
    }

    #[inline]
    fn swap(&mut self) {
        CONTEXT.with_borrow_mut(|current| std::mem::swap(current, &mut self.0));
    }

    #[inline]
    pub(super) fn enter(&mut self) -> impl Drop + '_ {
        struct Restore<'a>(
            &'a mut Binding,
            Option<Active>,
            Option<cpu::Sample>,
            std::marker::PhantomData<std::rc::Rc<()>>,
        );
        impl Drop for Restore<'_> {
            #[inline]
            fn drop(&mut self) {
                self.0.swap();
                ACTIVE.set(self.1);
                CPU.set(self.2);
            }
        }
        self.swap();
        Restore(
            self,
            ACTIVE.replace(None),
            CPU.replace(None),
            Default::default(),
        )
    }
}

impl Window {
    pub(super) fn cpu_at(&mut self, registry: &Registry, now: Instant) {
        CPU.set(self.start(registry.diagnostics.cpu_tracking.load(Relaxed), now));
    }
}

pub(crate) fn latest_cpu_sample() -> Option<cpu::Sample> {
    CPU.get()
}

/// Engine dispatch can be nested under the same wire command. Only the owner
/// measures that command; an EXEC child has a distinct argument vector.
pub(crate) struct Probe {
    start: Option<Instant>,
    previous: Option<Active>,
    cpu: Option<cpu::Sample>,
    thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl Probe {
    #[inline]
    pub(crate) fn start(args: Args<'_>) -> Self {
        let key = (args.at(0).as_ptr() as usize, args.len());
        let previous = ACTIVE.get();
        // A present context may have CPU tracking disabled. It still owns timing.
        let snapshot = if previous.is_none_or(|active| active.key != key) {
            CONTEXT.with_borrow(|context| context.as_ref().map(|_| CPU.get()))
        } else {
            None
        };
        if snapshot.is_some() {
            ACTIVE.set(Some(Active {
                key,
                transaction: args.at(0).eq_ignore_ascii_case(b"EXEC"),
                rejected: false,
                database: None,
            }));
        }
        Self {
            start: snapshot.is_some().then(Instant::now),
            previous,
            cpu: snapshot.flatten(),
            thread: Default::default(),
        }
    }
    #[cfg(any(feature = "timeseries", all(feature = "search", feature = "cluster")))]
    pub(crate) fn location(self, database: u64) -> Self {
        Self::set_location(database);
        self
    }
    pub(crate) fn set_location(database: u64) {
        ACTIVE.update(|active| {
            active.map(|mut active| {
                active.database = Some(database);
                active
            })
        });
    }
    #[inline]
    pub(crate) fn finish(mut self, args: Args<'_>, reply: &[u8], extra_bytes: usize) {
        if let Some(start) = self.start.take() {
            self.report(args, reply, extra_bytes, start.elapsed());
        }
    }

    fn report(&self, args: Args<'_>, reply: &[u8], extra_bytes: usize, duration: Duration) {
        let active = ACTIVE.get();
        let rejected = active.is_some_and(|active| {
            active.rejected && active.key == (args.at(0).as_ptr() as usize, args.len())
        });
        if !rejected {
            CONTEXT.with(|context| {
                if let Some(context) = context.borrow().as_ref() {
                    let stats = context.stats();
                    if stats.monitors.active() && !crate::client::monitor::owned(args) {
                        stats.monitors.feed(
                            &context.record,
                            args,
                            active.and_then(|active| active.database),
                        );
                    }
                    stats.record(
                        &context.record,
                        args,
                        duration,
                        reply,
                        extra_bytes,
                        self.previous.is_none_or(|active| active.transaction),
                        self.cpu,
                    );
                }
            });
        }
        ACTIVE.set(self.previous);
    }
    pub(crate) fn cancel(mut self) {
        if self.start.take().is_some() {
            ACTIVE.set(self.previous);
        }
    }
}
impl Drop for Probe {
    fn drop(&mut self) {
        if self.start.is_some() {
            ACTIVE.set(self.previous);
        }
    }
}
pub(crate) struct Children(Option<Active>, std::marker::PhantomData<std::rc::Rc<()>>);
impl Children {
    pub(crate) fn enter() -> Self {
        Self(ACTIVE.replace(None), Default::default())
    }
}
impl Drop for Children {
    fn drop(&mut self) {
        ACTIVE.set(self.0);
    }
}
pub(crate) fn command(args: Args<'_>, version: RespVersion, out: &mut Vec<u8>) -> bool {
    if ![b"SLOWLOG".as_slice(), b"LATENCY", b"HOTKEYS"]
        .iter()
        .any(|name| args.at(0).eq_ignore_ascii_case(name))
    {
        return false;
    }
    CONTEXT.with_borrow(|context| {
        context.as_ref().is_some_and(|context| {
            context.stats().command(
                args,
                version,
                #[cfg(feature = "cluster")]
                context.cluster.as_deref(),
                out,
            )
        })
    })
}
pub(crate) fn rejected(args: Args<'_>, reply: &[u8]) {
    CONTEXT.with_borrow(|context| {
        if let Some(context) = context {
            context.stats().reject(args, reply);
        }
    });
    if let Some(mut active) = ACTIVE.get()
        && active.key == (args.at(0).as_ptr() as usize, args.len())
    {
        active.rejected = true;
        ACTIVE.set(Some(active));
    }
}

/// Shared by retained command diagnostics and MONITOR. Indices follow the
/// validated command grammar, so a user's data named AUTH is not a credential.
pub(crate) fn redacted(args: Args<'_>, i: usize) -> bool {
    let verb = args.at(0);
    if verb.eq_ignore_ascii_case(b"AUTH") {
        return i > 0;
    }
    if verb.eq_ignore_ascii_case(b"HELLO") {
        return args
            .tail(1)
            .enumerate()
            .any(|(n, word)| word.eq_ignore_ascii_case(b"AUTH") && (i == n + 2 || i == n + 3));
    }
    if verb.eq_ignore_ascii_case(b"ACL")
        && args
            .get(1)
            .is_some_and(|sub| sub.eq_ignore_ascii_case(b"SETUSER"))
    {
        return i >= 3;
    }
    if verb.eq_ignore_ascii_case(b"CONFIG")
        && i > 2
        && args.at(i - 1).eq_ignore_ascii_case(b"requirepass")
    {
        return true;
    }
    if verb.eq_ignore_ascii_case(b"MIGRATE") {
        let mut at = 6;
        while at < args.len() {
            if args.at(at).eq_ignore_ascii_case(b"KEYS") {
                break;
            }
            if args.at(at).eq_ignore_ascii_case(b"AUTH") {
                if i == at + 1 {
                    return true;
                }
                at += 2;
            } else if args.at(at).eq_ignore_ascii_case(b"AUTH2") {
                if i == at + 1 || i == at + 2 {
                    return true;
                }
                at += 3;
            } else {
                at += 1;
            }
        }
    }
    false
}

use crate::commands::metadata::names;

fn command_index(args: Args<'_>) -> Option<usize> {
    let (index, metadata) = crate::commands::metadata::resolve(args)?;
    // A bare parent is observable, including its arity rejection. An unknown
    // subcommand is not a separately registered command identity.
    (!metadata.family || metadata.lookup.contains('|') || args.len() == 1).then_some(index)
}
// Keep accumulated time and the first latency buckets adjacent. Count
// every command exactly once in either histogram[0] or other_calls, so a
// totals-only query needs two loads regardless of the number of buckets.
#[derive(Default)]
#[repr(C)]
struct Counter {
    nanos: AtomicU64,
    histogram: [AtomicU64; BUCKETS],
    other_calls: AtomicU64,
    failures: AtomicU64,
    rejected: AtomicU64,
}
#[derive(Default)]
struct Totals {
    calls: u64,
    nanos: u64,
    failures: u64,
    rejected: u64,
    histogram: [u64; BUCKETS],
}

#[derive(Default)]
#[repr(C)]
struct LocalCounter {
    ticks: AtomicU64,
    nanos: AtomicU64,
    hist0: AtomicU64,
    other_calls: AtomicU64,
    failures: AtomicU64,
    rejected: AtomicU64,
    tail: OnceLock<Box<[AtomicU64; BUCKETS - 1]>>,
}

impl LocalCounter {
    #[inline(always)]
    fn add_relaxed(cell: &AtomicU64, delta: u64) {
        cell.store(cell.load(Relaxed).wrapping_add(delta), Relaxed);
    }

    fn reset(&self) {
        self.ticks.store(0, Relaxed);
        self.nanos.store(0, Relaxed);
        self.hist0.store(0, Relaxed);
        self.other_calls.store(0, Relaxed);
        self.failures.store(0, Relaxed);
        self.rejected.store(0, Relaxed);
        if let Some(tail) = self.tail.get() {
            for bucket in tail.iter() {
                bucket.store(0, Relaxed);
            }
        }
    }

    fn accumulate_into(&self, dst: &mut Totals, histogram: bool) {
        let first = self.hist0.load(Relaxed);
        dst.calls = dst
            .calls
            .saturating_add(first)
            .saturating_add(self.other_calls.load(Relaxed));
        let nanos = self
            .nanos
            .load(Relaxed)
            .saturating_add(clock::ticks_to_nanos(self.ticks.load(Relaxed)));
        dst.nanos = dst.nanos.saturating_add(nanos);
        dst.failures = dst.failures.saturating_add(self.failures.load(Relaxed));
        dst.rejected = dst.rejected.saturating_add(self.rejected.load(Relaxed));
        if histogram {
            dst.histogram[0] = dst.histogram[0].saturating_add(first);
            if let Some(tail) = self.tail.get() {
                for (to, from) in dst.histogram[1..].iter_mut().zip(tail.iter()) {
                    *to = to.saturating_add(from.load(Relaxed));
                }
            }
        }
    }

    fn fold_into_retired(&self, dst: &mut RetiredCounter) {
        let first = self.hist0.load(Relaxed);
        dst.other_calls = dst
            .other_calls
            .saturating_add(self.other_calls.load(Relaxed));
        dst.nanos = dst
            .nanos
            .saturating_add(self.nanos.load(Relaxed))
            .saturating_add(clock::ticks_to_nanos(self.ticks.load(Relaxed)));
        dst.failures = dst.failures.saturating_add(self.failures.load(Relaxed));
        dst.rejected = dst.rejected.saturating_add(self.rejected.load(Relaxed));
        dst.histogram[0] = dst.histogram[0].saturating_add(first);
        if let Some(tail) = self.tail.get() {
            for (to, from) in dst.histogram[1..].iter_mut().zip(tail.iter()) {
                *to = to.saturating_add(from.load(Relaxed));
            }
        }
    }
}

#[derive(Default)]
struct RetiredCounter {
    nanos: u64,
    other_calls: u64,
    failures: u64,
    rejected: u64,
    histogram: [u64; BUCKETS],
}

impl RetiredCounter {
    fn accumulate_into(&self, dst: &mut Totals, histogram: bool) {
        let first = self.histogram[0];
        dst.calls = dst
            .calls
            .saturating_add(first)
            .saturating_add(self.other_calls);
        dst.nanos = dst.nanos.saturating_add(self.nanos);
        dst.failures = dst.failures.saturating_add(self.failures);
        dst.rejected = dst.rejected.saturating_add(self.rejected);
        if histogram {
            for (to, from) in dst.histogram.iter_mut().zip(&self.histogram) {
                *to = to.saturating_add(*from);
            }
        }
    }
}

const EXTRA_SHIFT: usize = 5;
const EXTRA_BLOCK: usize = 1 << EXTRA_SHIFT;
const EXTRA_BLOCKS: usize = 32;

struct ExtraBlock {
    touched: AtomicU32,
    counters: [LocalCounter; EXTRA_BLOCK],
}

impl Default for ExtraBlock {
    fn default() -> Self {
        Self {
            touched: AtomicU32::new(0),
            counters: std::array::from_fn(|_| LocalCounter::default()),
        }
    }
}

#[repr(C, align(64))]
pub(crate) struct ThreadShard {
    generation: AtomicU64,
    touched_fast: AtomicU32,
    touched_extra: AtomicU32,
    fast: [LocalCounter; crate::engine::FAST_CMD_COUNT],
    reg_index: AtomicUsize,
    extra: OnceLock<Box<[OnceLock<Box<ExtraBlock>>; EXTRA_BLOCKS]>>,
}

impl ThreadShard {
    fn new(generation: u64, reg_index: usize) -> Self {
        Self {
            generation: AtomicU64::new(generation),
            touched_fast: AtomicU32::new(0),
            touched_extra: AtomicU32::new(0),
            reg_index: AtomicUsize::new(reg_index),
            fast: std::array::from_fn(|_| LocalCounter::default()),
            extra: OnceLock::new(),
        }
    }

    #[cold]
    fn reset_for_gen(&self, target_gen: u64) {
        self.generation.store(0, Release);
        let mut mask = self.touched_fast.load(Relaxed);
        while mask != 0 {
            let i = mask.trailing_zeros() as usize;
            mask &= mask - 1;
            self.fast[i].reset();
        }
        self.touched_fast.store(0, Relaxed);
        if let Some(extra) = self.extra.get() {
            let mut extra_mask = self.touched_extra.load(Relaxed);
            while extra_mask != 0 {
                let b = extra_mask.trailing_zeros() as usize;
                extra_mask &= extra_mask - 1;
                if let Some(block) = extra[b].get() {
                    let mut smask = block.touched.load(Relaxed);
                    while smask != 0 {
                        let s = smask.trailing_zeros() as usize;
                        smask &= smask - 1;
                        block.counters[s].reset();
                    }
                    block.touched.store(0, Relaxed);
                }
            }
            self.touched_extra.store(0, Relaxed);
        }
        self.generation.store(target_gen, Release);
    }

    #[inline]
    fn extra_counter(&self, cmd_id: u16) -> Option<&LocalCounter> {
        let index = usize::from(cmd_id);
        let b = index >> EXTRA_SHIFT;
        if b >= EXTRA_BLOCKS {
            return None;
        }
        let s = index & (EXTRA_BLOCK - 1);
        let extra = self
            .extra
            .get_or_init(|| Box::new(std::array::from_fn(|_| OnceLock::new())));
        let block = extra[b].get_or_init(|| Box::new(ExtraBlock::default()));
        let sbit = 1_u32 << s;
        let smask = block.touched.load(Relaxed);
        if (smask & sbit) == 0 {
            block.touched.store(smask | sbit, Release);
        }
        let bbit = 1_u32 << b;
        let bmask = self.touched_extra.load(Relaxed);
        if (bmask & bbit) == 0 {
            self.touched_extra.store(bmask | bbit, Release);
        }
        Some(&block.counters[s])
    }
}

struct OwnedThreadShard {
    stats_id: u64,
    stats: Weak<Stats>,
    shard: Arc<ThreadShard>,
}

struct ThreadShardStore {
    entries: Vec<OwnedThreadShard>,
}

impl Drop for ThreadShardStore {
    fn drop(&mut self) {
        let _ = FAST_SHARD_ID.try_with(|id| id.set(0));
        let _ = FAST_SHARD_PTR.try_with(|ptr| ptr.set(std::ptr::null()));
        for entry in self.entries.drain(..) {
            if let Some(stats) = entry.stats.upgrade() {
                stats.retire_thread_shard(&entry.shard);
            }
        }
    }
}

#[derive(Default)]
struct Summary {
    calls: u64,
    nanos: u64,
    failures: u64,
    rejected: u64,
}

#[derive(Default)]
struct LocalRegistry {
    shards: Vec<Arc<ThreadShard>>,
    retired: Vec<(usize, RetiredCounter)>,
}

impl LocalRegistry {
    fn retired_entry(&mut self, index: usize) -> &mut RetiredCounter {
        if let Some(pos) = self.retired.iter().position(|(id, _)| *id == index) {
            return &mut self.retired[pos].1;
        }
        self.retired.push((index, RetiredCounter::default()));
        &mut self.retired.last_mut().unwrap().1
    }
}
#[derive(Clone)]
pub(crate) struct Options {
    pub slow_us: i64,
    pub slow_len: usize,
    pub slow_argc: usize,
    pub slow_string: usize,
    pub latency_ms: u64,
    pub tracking: bool,
    pub percentiles: Vec<f64>,
    pub off_cpu: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            slow_us: 10_000,
            slow_len: 128,
            slow_argc: 32,
            slow_string: 128,
            latency_ms: 0,
            tracking: true,
            percentiles: vec![50.0, 99.0, 99.9],
            off_cpu: true,
        }
    }
}
pub(crate) static INITIAL: OnceLock<Options> = OnceLock::new();
impl Options {
    pub(crate) fn rows(&self) -> Vec<(&'static [u8], Vec<u8>)> {
        [
            ("slowlog-log-slower-than", self.slow_us.to_string()),
            ("slowlog-max-len", self.slow_len.to_string()),
            ("slowlog-entry-max-argc", self.slow_argc.to_string()),
            ("slowlog-entry-max-string-len", self.slow_string.to_string()),
            ("latency-monitor-threshold", self.latency_ms.to_string()),
            (
                "off-cpu-tracking",
                if self.off_cpu { "yes" } else { "no" }.to_owned(),
            ),
            (
                "latency-tracking",
                if self.tracking { "yes" } else { "no" }.into(),
            ),
            (
                "latency-tracking-info-percentiles",
                self.percentiles
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.as_bytes(), v.into_bytes()))
        .collect()
    }
    pub(crate) fn set(&mut self, name: &[u8], value: &[u8]) -> Option<Result<(), String>> {
        Some(match name {
            b"slowlog-log-slower-than" => std::str::from_utf8(value)
                .ok()
                .and_then(|s| s.parse::<i64>().ok())
                .filter(|v| *v >= -1)
                .ok_or_else(|| {
                    "argument must be between -1 and 9223372036854775807 inclusive".into()
                })
                .map(|v| self.slow_us = v),
            b"slowlog-max-len" => crate::config::integer(value, 0, isize::MAX as u64, false)
                .map(|v| self.slow_len = v as usize),
            b"slowlog-entry-max-argc" => crate::config::integer(value, 2, i32::MAX as u64, false)
                .map(|v| self.slow_argc = v as usize),
            b"slowlog-entry-max-string-len" => {
                crate::config::integer(value, 1, isize::MAX as u64, false)
                    .map(|v| self.slow_string = v as usize)
            }
            b"latency-monitor-threshold" => {
                crate::config::integer(value, 0, i64::MAX as u64, false)
                    .map(|v| self.latency_ms = v)
            }
            b"latency-tracking" => {
                if value.eq_ignore_ascii_case(b"yes") || value.eq_ignore_ascii_case(b"no") {
                    self.tracking = value.eq_ignore_ascii_case(b"yes");
                    Ok(())
                } else {
                    Err("argument must be 'yes' or 'no'".into())
                }
            }
            b"off-cpu-tracking" => {
                if value.eq_ignore_ascii_case(b"yes") || value.eq_ignore_ascii_case(b"no") {
                    self.off_cpu = value.eq_ignore_ascii_case(b"yes");
                    Ok(())
                } else {
                    Err("argument must be 'yes' or 'no'".into())
                }
            }
            b"latency-tracking-info-percentiles" => {
                let values = std::str::from_utf8(value).ok().map(|s| {
                    s.split_whitespace()
                        .map(str::parse::<f64>)
                        .collect::<Result<Vec<_>, _>>()
                });
                match values {
                    Some(Ok(values)) if values.iter().all(|v| v.is_finite()) => {
                        if values.iter().any(|v| *v < 0.0 || *v > 100.0) {
                            return Some(Err("latency-tracking-info-percentiles parameters should sit between [0.0,100.0]".into()));
                        }
                        self.percentiles = values;
                        Ok(())
                    }
                    _ => Err("Invalid latency-tracking-info-percentiles parameters".into()),
                }
            }
            _ => return None,
        })
    }
}
struct Slow {
    id: u64,
    seconds: u64,
    micros: u64,
    args: Vec<Vec<u8>>,
    address: Vec<u8>,
    name: Vec<u8>,
    argc: usize,
    cpu_micros: u64,
}
#[derive(Default)]
struct Event {
    samples: VecDeque<(u64, u64)>,
    maximum: u64,
}
pub(crate) struct Stats {
    id: u64,
    pub(crate) monitors: crate::client::monitor::Hub,
    counters: OnceLock<Vec<OnceLock<Box<[Counter; STRIPES]>>>>,
    locals: Mutex<LocalRegistry>,
    reset_gen: AtomicU64,
    obs_flags: AtomicU8,
    options: Mutex<Options>,
    slow_us: AtomicI64,
    slow_len: AtomicUsize,
    latency_ms: AtomicU64,
    tracking: AtomicBool,
    slow: Mutex<VecDeque<Slow>>,
    next_id: AtomicU64,
    events: Mutex<BTreeMap<String, Event>>,
    hot: Mutex<Option<hotkeys::Session>>,
    hot_active: AtomicBool,
    cpu_tracking: AtomicBool,
    errors: Mutex<BTreeMap<String, u64>>,
    errors_enabled: AtomicBool,
    error_count: AtomicU64,
    slow_count: AtomicU64,
    slow_sum: AtomicU64,
    slow_max: AtomicU64,
    off_cpu_events: AtomicU64,
}
impl Default for Stats {
    fn default() -> Self {
        let o = INITIAL.get().cloned().unwrap_or_default();
        let off_cpu = o.off_cpu;
        let obs_flags = Self::compute_obs_flags(&o, false);
        Self {
            id: NEXT_STATS_ID.fetch_add(1, Relaxed),
            monitors: Default::default(),
            counters: OnceLock::new(),
            locals: Mutex::default(),
            reset_gen: AtomicU64::new(1),
            obs_flags: AtomicU8::new(obs_flags),
            slow_us: AtomicI64::new(o.slow_us),
            slow_len: AtomicUsize::new(o.slow_len),
            latency_ms: AtomicU64::new(o.latency_ms),
            tracking: AtomicBool::new(o.tracking),
            options: Mutex::new(o),
            slow: Mutex::default(),
            next_id: AtomicU64::new(0),
            events: Mutex::default(),
            hot: Mutex::default(),
            hot_active: AtomicBool::new(false),
            cpu_tracking: AtomicBool::new(off_cpu),
            errors: Mutex::default(),
            errors_enabled: AtomicBool::new(true),
            error_count: AtomicU64::new(0),
            slow_count: AtomicU64::new(0),
            slow_sum: AtomicU64::new(0),
            slow_max: AtomicU64::new(0),
            off_cpu_events: AtomicU64::new(0),
        }
    }
}
impl Stats {
    fn compute_obs_flags(options: &Options, hot_active: bool) -> u8 {
        let mut flags = 0_u8;
        if options.tracking {
            flags |= OBS_TRACKING;
        }
        if (0..2).contains(&options.slow_us) && options.slow_len != 0 {
            flags |= OBS_SLOW_LT_2;
        }
        if hot_active {
            flags |= OBS_HOT_ACTIVE;
        }
        if options.off_cpu && options.slow_us >= 0 && options.slow_len != 0 {
            flags |= OBS_CPU_TRACKING;
        }
        flags
    }

    pub(super) fn set_hot_active(&self, active: bool) {
        self.hot_active.store(active, Relaxed);
        if active {
            self.obs_flags.fetch_or(OBS_HOT_ACTIVE, Release);
        } else {
            self.obs_flags.fetch_and(!OBS_HOT_ACTIVE, Release);
        }
    }

    #[inline(always)]
    pub(crate) fn obs_flags(&self) -> u8 {
        self.obs_flags.load(Relaxed)
    }

    #[inline(always)]
    pub(crate) fn cpu_tracking_enabled(&self) -> bool {
        (self.obs_flags() & OBS_CPU_TRACKING) != 0
    }

    #[cold]
    fn resolve_thread_shard(self: &Arc<Self>) -> Option<*const ThreadShard> {
        THREAD_SHARDS
            .try_with(|store| {
                let mut store = store.borrow_mut();
                FAST_SHARD_ID.set(0);
                FAST_SHARD_PTR.set(std::ptr::null());
                store.entries.retain(|e| e.stats.strong_count() > 0);
                if let Some(existing) = store.entries.iter().find(|e| e.stats_id == self.id) {
                    let ptr = Arc::as_ptr(&existing.shard);
                    FAST_SHARD_ID.set(self.id);
                    FAST_SHARD_PTR.set(ptr);
                    return ptr;
                }
                let mut locals = self.locals.lock().unwrap();
                let generation = self.reset_gen.load(Acquire);
                let reg_index = locals.shards.len();
                let shard = Arc::new(ThreadShard::new(generation, reg_index));
                locals.shards.push(Arc::clone(&shard));
                drop(locals);
                let ptr = Arc::as_ptr(&shard);
                store.entries.push(OwnedThreadShard {
                    stats_id: self.id,
                    stats: Arc::downgrade(self),
                    shard,
                });
                FAST_SHARD_ID.set(self.id);
                FAST_SHARD_PTR.set(ptr);
                ptr
            })
            .ok()
    }

    fn retire_thread_shard(&self, shard: &Arc<ThreadShard>) {
        let mut locals = self.locals.lock().unwrap();
        let idx = shard.reg_index.load(Relaxed);
        if idx < locals.shards.len() && Arc::ptr_eq(&locals.shards[idx], shard) {
            locals.shards.swap_remove(idx);
            if idx < locals.shards.len() {
                locals.shards[idx].reg_index.store(idx, Relaxed);
            }
        }
        if shard.generation.load(Acquire) == self.reset_gen.load(Acquire) {
            let mut mask = shard.touched_fast.load(Acquire);
            while mask != 0 {
                let i = mask.trailing_zeros() as usize;
                mask &= mask - 1;
                let cmd_id = crate::engine::FAST_CMD_IDS[i];
                let entry = locals.retired_entry(usize::from(cmd_id));
                shard.fast[i].fold_into_retired(entry);
            }
            if let Some(extra) = shard.extra.get() {
                let mut extra_mask = shard.touched_extra.load(Acquire);
                while extra_mask != 0 {
                    let b = extra_mask.trailing_zeros() as usize;
                    extra_mask &= extra_mask - 1;
                    if let Some(block) = extra[b].get() {
                        let mut smask = block.touched.load(Acquire);
                        while smask != 0 {
                            let s = smask.trailing_zeros() as usize;
                            smask &= smask - 1;
                            let cmd_id = (b << EXTRA_SHIFT) | s;
                            let entry = locals.retired_entry(cmd_id);
                            block.counters[s].fold_into_retired(entry);
                        }
                    }
                }
            }
        }
    }

    #[inline(always)]
    pub(crate) fn current_thread_shard(self: &Arc<Self>) -> Option<&ThreadShard> {
        if FAST_SHARD_ID.get() == self.id {
            // SAFETY: `self` is live for this call and `self.id` is unique and
            // monotonic, so the owning `Arc<ThreadShard>` inside `THREAD_SHARDS`
            // remains live for the duration of this borrow.
            Some(unsafe { &*FAST_SHARD_PTR.get() })
        } else {
            self.resolve_thread_shard().map(|ptr| unsafe { &*ptr })
        }
    }

    #[inline(always)]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_fast_ticks(
        self: &Arc<Self>,
        cmd: crate::engine::FastCmd,
        delta_ticks: u64,
        flags: u8,
        ticks_2us: u64,
        args: Args<'_>,
        reply: &[u8],
        extra_reply_bytes: usize,
        client: &Record,
        cpu_start: Option<cpu::Sample>,
        cached_shard: Option<&ThreadShard>,
    ) -> Option<cpu::Sample> {
        let shard = match cached_shard {
            Some(s) => s,
            None => match self.current_thread_shard() {
                Some(s) => s,
                None => {
                    self.record_fallback(
                        client,
                        args,
                        Duration::from_nanos(clock::ticks_to_nanos(delta_ticks)),
                        reply,
                        extra_reply_bytes,
                        cpu_start,
                    );
                    return CPU.get();
                }
            },
        };
        let target_gen = self.reset_gen.load(Relaxed);
        if shard.generation.load(Relaxed) != target_gen {
            shard.reset_for_gen(target_gen);
        }
        let slot = cmd.slot();
        let bit = 1_u32 << slot;
        let mask = shard.touched_fast.load(Relaxed);
        if (mask & bit) == 0 {
            shard.touched_fast.store(mask | bit, Release);
        }
        if reply.first() == Some(&b'-') {
            return self.record_fast_failed(
                &shard.fast[slot],
                cmd.id(),
                delta_ticks,
                true,
                args,
                reply,
                client,
                cpu_start,
            );
        }
        let c = &shard.fast[slot];
        LocalCounter::add_relaxed(&c.ticks, delta_ticks);
        if (flags & (OBS_SLOW_LT_2 | OBS_HOT_ACTIVE)) == 0 && delta_ticks < ticks_2us {
            if (flags & OBS_TRACKING) != 0 {
                LocalCounter::add_relaxed(&c.hist0, 1);
            } else {
                LocalCounter::add_relaxed(&c.other_calls, 1);
            }
            return None;
        }
        self.record_fast_slow(
            c,
            cmd.id(),
            clock::ticks_to_nanos(delta_ticks),
            flags,
            args,
            reply.len().saturating_add(extra_reply_bytes),
            client,
            cpu_start,
        )
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_extra_ticks(
        self: &Arc<Self>,
        cmd_id: u16,
        delta_ticks: u64,
        flags: u8,
        ticks_2us: u64,
        args: Args<'_>,
        reply: &[u8],
        extra_reply_bytes: usize,
        client: &Record,
        cpu_start: Option<cpu::Sample>,
        cached_shard: Option<&ThreadShard>,
    ) -> Option<cpu::Sample> {
        let shard = match cached_shard {
            Some(s) => s,
            None => match self.current_thread_shard() {
                Some(s) => s,
                None => {
                    self.record_fallback(
                        client,
                        args,
                        Duration::from_nanos(clock::ticks_to_nanos(delta_ticks)),
                        reply,
                        extra_reply_bytes,
                        cpu_start,
                    );
                    return CPU.get();
                }
            },
        };
        let target_gen = self.reset_gen.load(Relaxed);
        if shard.generation.load(Relaxed) != target_gen {
            shard.reset_for_gen(target_gen);
        }
        let Some(c) = shard.extra_counter(cmd_id) else {
            self.record_fallback(
                client,
                args,
                Duration::from_nanos(clock::ticks_to_nanos(delta_ticks)),
                reply,
                extra_reply_bytes,
                cpu_start,
            );
            return CPU.get();
        };
        if reply.first() == Some(&b'-') {
            return self.record_fast_failed(
                c,
                cmd_id,
                delta_ticks,
                true,
                args,
                reply,
                client,
                cpu_start,
            );
        }
        LocalCounter::add_relaxed(&c.ticks, delta_ticks);
        if (flags & (OBS_SLOW_LT_2 | OBS_HOT_ACTIVE)) == 0 && delta_ticks < ticks_2us {
            if (flags & OBS_TRACKING) != 0 {
                LocalCounter::add_relaxed(&c.hist0, 1);
            } else {
                LocalCounter::add_relaxed(&c.other_calls, 1);
            }
            return None;
        }
        self.record_fast_slow(
            c,
            cmd_id,
            clock::ticks_to_nanos(delta_ticks),
            flags,
            args,
            reply.len().saturating_add(extra_reply_bytes),
            client,
            cpu_start,
        )
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_extra_nanos(
        self: &Arc<Self>,
        cmd_id: u16,
        nanos: u64,
        args: Args<'_>,
        reply: &[u8],
        extra_reply_bytes: usize,
        client: &Record,
        cpu_start: Option<cpu::Sample>,
    ) -> Option<cpu::Sample> {
        let Some(shard) = self.current_thread_shard() else {
            self.record_fallback(
                client,
                args,
                Duration::from_nanos(nanos),
                reply,
                extra_reply_bytes,
                cpu_start,
            );
            return CPU.get();
        };
        let target_gen = self.reset_gen.load(Relaxed);
        if shard.generation.load(Relaxed) != target_gen {
            shard.reset_for_gen(target_gen);
        }
        let Some(c) = shard.extra_counter(cmd_id) else {
            self.record_fallback(
                client,
                args,
                Duration::from_nanos(nanos),
                reply,
                extra_reply_bytes,
                cpu_start,
            );
            return CPU.get();
        };
        if reply.first() == Some(&b'-') {
            return self
                .record_fast_failed(c, cmd_id, nanos, false, args, reply, client, cpu_start);
        }
        let flags = self.obs_flags.load(Relaxed);
        LocalCounter::add_relaxed(&c.nanos, nanos);
        if (flags & (OBS_SLOW_LT_2 | OBS_HOT_ACTIVE)) == 0 && nanos < 2_000 {
            if (flags & OBS_TRACKING) != 0 {
                LocalCounter::add_relaxed(&c.hist0, 1);
            } else {
                LocalCounter::add_relaxed(&c.other_calls, 1);
            }
            return None;
        }
        self.record_fast_slow(
            c,
            cmd_id,
            nanos,
            flags,
            args,
            reply.len().saturating_add(extra_reply_bytes),
            client,
            cpu_start,
        )
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn record_fast_nanos(
        self: &Arc<Self>,
        cmd: crate::engine::FastCmd,
        nanos: u64,
        args: Args<'_>,
        reply: &[u8],
        extra_reply_bytes: usize,
        client: &Record,
        cpu_start: Option<cpu::Sample>,
    ) -> Option<cpu::Sample> {
        let Some(shard) = self.current_thread_shard() else {
            self.record_fallback(
                client,
                args,
                Duration::from_nanos(nanos),
                reply,
                extra_reply_bytes,
                cpu_start,
            );
            return CPU.get();
        };
        let target_gen = self.reset_gen.load(Relaxed);
        if shard.generation.load(Relaxed) != target_gen {
            shard.reset_for_gen(target_gen);
        }
        let slot = cmd.slot();
        let bit = 1_u32 << slot;
        let mask = shard.touched_fast.load(Relaxed);
        if (mask & bit) == 0 {
            shard.touched_fast.store(mask | bit, Release);
        }
        if reply.first() == Some(&b'-') {
            return self.record_fast_failed(
                &shard.fast[slot],
                cmd.id(),
                nanos,
                false,
                args,
                reply,
                client,
                cpu_start,
            );
        }
        let flags = self.obs_flags.load(Relaxed);
        let c = &shard.fast[slot];
        LocalCounter::add_relaxed(&c.nanos, nanos);
        if (flags & (OBS_SLOW_LT_2 | OBS_HOT_ACTIVE)) == 0 && nanos < 2_000 {
            if (flags & OBS_TRACKING) != 0 {
                LocalCounter::add_relaxed(&c.hist0, 1);
            } else {
                LocalCounter::add_relaxed(&c.other_calls, 1);
            }
            return None;
        }
        self.record_fast_slow(
            c,
            cmd.id(),
            nanos,
            flags,
            args,
            reply.len().saturating_add(extra_reply_bytes),
            client,
            cpu_start,
        )
    }

    #[cold]
    fn record_fallback(
        &self,
        client: &Record,
        args: Args<'_>,
        duration: Duration,
        reply: &[u8],
        extra_reply_bytes: usize,
        cpu_start: Option<cpu::Sample>,
    ) {
        self.record(
            client,
            args,
            duration,
            reply,
            extra_reply_bytes,
            true,
            cpu_start,
        );
    }

    #[cold]
    #[allow(clippy::too_many_arguments)]
    fn record_fast_failed(
        &self,
        c: &LocalCounter,
        cmd_id: u16,
        delta: u64,
        is_ticks: bool,
        args: Args<'_>,
        reply: &[u8],
        client: &Record,
        cpu_start: Option<cpu::Sample>,
    ) -> Option<cpu::Sample> {
        if self.record_error(args, reply) {
            return None;
        }
        let flags = self.obs_flags.load(Relaxed);
        LocalCounter::add_relaxed(&c.failures, 1);
        let nanos = if is_ticks {
            LocalCounter::add_relaxed(&c.ticks, delta);
            clock::ticks_to_nanos(delta)
        } else {
            LocalCounter::add_relaxed(&c.nanos, delta);
            delta
        };
        self.record_fast_slow(
            c,
            cmd_id,
            nanos,
            flags,
            args,
            reply.len(),
            client,
            cpu_start,
        )
    }

    #[cold]
    #[allow(clippy::too_many_arguments)]
    fn record_fast_slow(
        &self,
        c: &LocalCounter,
        cmd_id: u16,
        nanos: u64,
        flags: u8,
        args: Args<'_>,
        reply_bytes: usize,
        client: &Record,
        cpu_start: Option<cpu::Sample>,
    ) -> Option<cpu::Sample> {
        let tracking = (flags & OBS_TRACKING) != 0;
        if tracking && nanos < 2_000 {
            LocalCounter::add_relaxed(&c.hist0, 1);
        } else {
            LocalCounter::add_relaxed(&c.other_calls, 1);
            if tracking && nanos >= 2_000 {
                let micros = nanos / 1_000;
                let bucket = (micros.ilog2() as usize).min(BUCKETS - 1) - 1;
                let tail = c
                    .tail
                    .get_or_init(|| Box::new(std::array::from_fn(|_| AtomicU64::new(0))));
                LocalCounter::add_relaxed(&tail[bucket], 1);
            }
        }
        let micros = nanos / 1_000;
        let threshold = self.slow_us.load(Relaxed);
        let mut refreshed_cpu = None;
        if threshold >= 0
            && micros >= threshold as u64
            && self.slow_len.load(Relaxed) != 0
            && !names()[usize::from(cmd_id)].skip_slowlog
        {
            refreshed_cpu = self.slow_entry(client, args, micros, cpu_start);
        }
        if refreshed_cpu.is_none()
            && micros >= 250
            && cpu_start.is_some()
            && self.cpu_tracking.load(Relaxed)
        {
            refreshed_cpu = cpu::sample();
            if let Some(now) = refreshed_cpu {
                CPU.set(Some(now));
            }
        }
        let latency_ms = self.latency_ms.load(Relaxed);
        if latency_ms != 0 && micros / 1000 >= latency_ms {
            self.event("command", micros / 1000);
        }
        if (flags & OBS_HOT_ACTIVE) != 0 {
            self.note_hot(args, micros, reply_bytes);
        }
        refreshed_cpu
    }

    pub(crate) fn options(&self) -> Options {
        self.options.lock().unwrap().clone()
    }
    pub(crate) fn configure(&self, options: Options) {
        self.slow_us.store(options.slow_us, Relaxed);
        self.latency_ms.store(options.latency_ms, Relaxed);
        self.tracking.store(options.tracking, Relaxed);
        self.cpu_tracking.store(options.off_cpu, Relaxed);
        {
            let mut slow = self.slow.lock().unwrap();
            self.slow_len.store(options.slow_len, Relaxed);
            slow.truncate(options.slow_len);
        }
        let mut guard = self.options.lock().unwrap();
        let flags = Self::compute_obs_flags(&options, self.hot_active.load(Relaxed));
        self.obs_flags.store(flags, Release);
        *guard = options;
    }
    #[allow(clippy::too_many_arguments)]
    fn record(
        &self,
        client: &Record,
        args: Args<'_>,
        duration: Duration,
        reply: &[u8],
        extra: usize,
        hot: bool,
        cpu_start: Option<cpu::Sample>,
    ) {
        let failed = reply.first() == Some(&b'-');
        if failed && self.record_error(args, reply) {
            return;
        }
        let Some(index) = client
            .cached_command(args.at(0))
            .or_else(|| command_index(args))
        else {
            return;
        };
        let counters = self
            .counters
            .get_or_init(|| (0..names().len()).map(|_| OnceLock::new()).collect());
        let stripes =
            counters[index].get_or_init(|| Box::new(std::array::from_fn(|_| Counter::default())));
        let c = &stripes[STRIPE.with(|stripe| *stripe)];
        let nanos = if duration.as_secs() == 0 {
            u64::from(duration.subsec_nanos())
        } else {
            duration.as_nanos().min(u128::from(u64::MAX)) as u64
        };
        c.nanos.fetch_add(nanos, Relaxed);
        if failed {
            c.failures.fetch_add(1, Relaxed);
        }
        // The first bucket covers both 0 and 1 µs. No millisecond event
        // can fire here. Don't compute a bucket or load the event threshold.
        let tracking = self.tracking.load(Relaxed);
        let threshold = self.slow_us.load(Relaxed);
        let hot = hot && self.hot_active.load(Relaxed);
        if tracking && nanos < 2_000 {
            c.histogram[0].fetch_add(1, Relaxed);
        } else {
            c.other_calls.fetch_add(1, Relaxed);
        }
        if nanos < 2_000 && !hot && !(0..2).contains(&threshold) {
            return;
        }
        let micros = duration.as_micros().min(u128::from(u64::MAX)) as u64;
        if tracking && micros >= 2 {
            c.histogram[(micros.ilog2() as usize).min(BUCKETS - 1)].fetch_add(1, Relaxed);
        }
        if threshold >= 0
            && micros >= threshold as u64
            && self.slow_len.load(Relaxed) != 0
            && !names()[index].skip_slowlog
        {
            self.slow_entry(client, args, micros, cpu_start);
        }
        let threshold = self.latency_ms.load(Relaxed);
        if threshold != 0 && micros / 1000 >= threshold {
            self.event("command", micros / 1000);
        }
        if hot {
            self.note_hot(args, micros, reply.len().saturating_add(extra));
        }
    }
    /// Arity errors count as rejected, other errors as failed executions.
    #[cold]
    fn record_error(&self, args: Args<'_>, reply: &[u8]) -> bool {
        let rejected = crate::commands::metadata::resolve(args).is_some_and(|(_, metadata)| {
            let arity = metadata.arity;
            arity > 0 && args.len() != arity as usize
                || arity < 0 && args.len() < arity.unsigned_abs() as usize
        });
        if rejected {
            self.reject(args, reply);
        } else {
            self.error(reply);
        }
        rejected
    }

    #[cold]
    fn slow_entry(
        &self,
        client: &Record,
        args: Args<'_>,
        micros: u64,
        cpu_start: Option<cpu::Sample>,
    ) -> Option<cpu::Sample> {
        let (argc, max_bytes) = {
            let options = self.options.lock().unwrap();
            (args.len().min(options.slow_argc), options.slow_string)
        };
        let retained = (0..argc)
            .map(|i| {
                if i + 1 == argc && argc < args.len() {
                    return format!("... ({} more arguments)", args.len() - argc + 1).into_bytes();
                }
                let raw = args.at(i);
                // Authentication material must never enter a retained command log.
                if redacted(args, i) {
                    return b"(redacted)".to_vec();
                }
                let mut bytes = raw[..raw.len().min(max_bytes)].to_vec();
                if raw.len() > max_bytes {
                    bytes.extend_from_slice(
                        format!("... ({} more bytes)", raw.len() - max_bytes).as_bytes(),
                    );
                }
                bytes
            })
            .collect();
        let (address, name) = client.slow_identity();
        let mut fresh_cpu = None;
        let entry = Slow {
            id: self.next_id.fetch_add(1, Relaxed),
            seconds: unix_millis() / 1000,
            micros,
            args: retained,
            address,
            name,
            argc: args.len(),
            cpu_micros: if micros >= 10_000 && self.cpu_tracking.load(Relaxed) {
                cpu_start
                    .and_then(|start| {
                        cpu::sample().map(|now| {
                            let used = now.micros.saturating_sub(start.micros).min(micros);
                            CPU.set(Some(now));
                            fresh_cpu = Some(now);
                            if micros.saturating_sub(used) >= 10_000 {
                                self.off_cpu_events.fetch_add(1, Relaxed);
                            }
                            used
                        })
                    })
                    .unwrap_or(0)
            } else {
                0
            },
        };
        self.slow_count.fetch_add(1, Relaxed);
        self.slow_sum.fetch_add(micros, Relaxed);
        self.slow_max.fetch_max(micros, Relaxed);
        self.retain_slow(entry);
        fresh_cpu
    }
    fn retain_slow(&self, entry: Slow) {
        // CONFIG may have shrunk or disabled the log while we copied the
        // arguments. Use the capacity in effect at publication.
        let mut slow = self.slow.lock().unwrap();
        let limit = self.slow_len.load(Relaxed);
        if limit == 0 {
            return;
        }
        // Make room without doubling a full deque. Release the old arguments
        // outside the mutex, before returning from this command.
        let retired = if slow.len() == limit {
            slow.pop_back()
        } else {
            None
        };
        slow.push_front(entry);
        drop(slow);
        drop(retired);
    }
    pub(crate) fn reject(&self, args: Args<'_>, reply: &[u8]) {
        self.error(reply);
        let Some(index) = command_index(args) else {
            return;
        };
        let counters = self
            .counters
            .get_or_init(|| (0..names().len()).map(|_| OnceLock::new()).collect());
        let stripes =
            counters[index].get_or_init(|| Box::new(std::array::from_fn(|_| Counter::default())));
        STRIPE.with(|stripe| {
            stripes[*stripe].rejected.fetch_add(1, Relaxed);
        });
    }
    #[cold]
    fn error(&self, reply: &[u8]) {
        if reply.first() != Some(&b'-') {
            return;
        }
        self.error_count.fetch_add(1, Relaxed);
        if !self.errors_enabled.load(Relaxed) {
            return;
        }
        let prefix = reply
            .iter()
            .take(32)
            .position(|byte| *byte == b' ')
            .and_then(|end| std::str::from_utf8(&reply[1..end]).ok())
            .unwrap_or("ERR");
        let name = prefix
            .chars()
            .map(|c| {
                if c == '\r' || c == '\n' || c == ':' {
                    '_'
                } else {
                    c
                }
            })
            .collect::<String>();
        let mut errors = self.errors.lock().unwrap();
        if !errors.contains_key(&name) && errors.len() >= 128 {
            self.errors_enabled.store(false, Relaxed);
            return;
        }
        *errors.entry(name).or_default() += 1;
    }
    pub(crate) fn error_info(&self) -> String {
        use std::fmt::Write;
        let mut out = String::from("# Errorstats\r\n");
        for (name, count) in self.errors.lock().unwrap().iter() {
            let _ = write!(out, "errorstat_{name}:count={count}\r\n");
        }
        out
    }
    #[cold]
    pub(crate) fn event(&self, name: &str, millis: u64) {
        let mut events = self.events.lock().unwrap();
        let event = events.entry(name.into()).or_default();
        let now = unix_millis() / 1000;
        event.maximum = event.maximum.max(millis);
        if let Some((at, value)) = event.samples.back_mut()
            && *at == now
        {
            *value = (*value).max(millis);
            return;
        }
        event.samples.push_back((now, millis));
        if event.samples.len() > 160 {
            event.samples.pop_front();
        }
    }
    fn total_calls_only(&self) -> u64 {
        let mut calls = 0_u64;
        {
            let locals = self.locals.lock().unwrap();
            let target_gen = self.reset_gen.load(Acquire);
            for (_, retired) in &locals.retired {
                calls = calls
                    .saturating_add(retired.histogram[0])
                    .saturating_add(retired.other_calls);
            }
            for shard in &locals.shards {
                if shard.generation.load(Acquire) != target_gen {
                    continue;
                }
                let mut mask = shard.touched_fast.load(Acquire);
                while mask != 0 {
                    let i = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let c = &shard.fast[i];
                    calls = calls
                        .saturating_add(c.hist0.load(Relaxed))
                        .saturating_add(c.other_calls.load(Relaxed));
                }
                if let Some(extra) = shard.extra.get() {
                    let mut extra_mask = shard.touched_extra.load(Acquire);
                    while extra_mask != 0 {
                        let b = extra_mask.trailing_zeros() as usize;
                        extra_mask &= extra_mask - 1;
                        if let Some(block) = extra[b].get() {
                            let mut smask = block.touched.load(Acquire);
                            while smask != 0 {
                                let s = smask.trailing_zeros() as usize;
                                smask &= smask - 1;
                                let c = &block.counters[s];
                                calls = calls
                                    .saturating_add(c.hist0.load(Relaxed))
                                    .saturating_add(c.other_calls.load(Relaxed));
                            }
                        }
                    }
                }
            }
        }
        if let Some(all) = self.counters.get() {
            for slot in all.iter() {
                let Some(stripes) = slot.get() else { continue };
                for c in stripes.iter() {
                    calls = calls
                        .saturating_add(c.histogram[0].load(Relaxed))
                        .saturating_add(c.other_calls.load(Relaxed));
                }
            }
        }
        calls
    }

    fn summaries(&self) -> Vec<(&'static str, Summary)> {
        let catalog = names();
        let mut rows: Vec<(usize, Summary)> = Vec::new();
        fn entry<T: Default>(rows: &mut Vec<(usize, T)>, index: usize) -> &mut T {
            if let Some(pos) = rows.iter().position(|(id, _)| *id == index) {
                return &mut rows[pos].1;
            }
            rows.push((index, T::default()));
            &mut rows.last_mut().unwrap().1
        }
        {
            let locals = self.locals.lock().unwrap();
            let target_gen = self.reset_gen.load(Acquire);
            for &(index, ref retired) in &locals.retired {
                let t = entry(&mut rows, index);
                t.calls = t
                    .calls
                    .saturating_add(retired.histogram[0])
                    .saturating_add(retired.other_calls);
                t.nanos = t.nanos.saturating_add(retired.nanos);
                t.failures = t.failures.saturating_add(retired.failures);
                t.rejected = t.rejected.saturating_add(retired.rejected);
            }
            for shard in &locals.shards {
                if shard.generation.load(Acquire) != target_gen {
                    continue;
                }
                let mut mask = shard.touched_fast.load(Acquire);
                while mask != 0 {
                    let i = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let cmd_id = crate::engine::FAST_CMD_IDS[i];
                    let c = &shard.fast[i];
                    let t = entry(&mut rows, usize::from(cmd_id));
                    t.calls = t
                        .calls
                        .saturating_add(c.hist0.load(Relaxed))
                        .saturating_add(c.other_calls.load(Relaxed));
                    t.nanos = t
                        .nanos
                        .saturating_add(c.nanos.load(Relaxed))
                        .saturating_add(clock::ticks_to_nanos(c.ticks.load(Relaxed)));
                    t.failures = t.failures.saturating_add(c.failures.load(Relaxed));
                    t.rejected = t.rejected.saturating_add(c.rejected.load(Relaxed));
                }
                if let Some(extra) = shard.extra.get() {
                    let mut extra_mask = shard.touched_extra.load(Acquire);
                    while extra_mask != 0 {
                        let b = extra_mask.trailing_zeros() as usize;
                        extra_mask &= extra_mask - 1;
                        if let Some(block) = extra[b].get() {
                            let mut smask = block.touched.load(Acquire);
                            while smask != 0 {
                                let s = smask.trailing_zeros() as usize;
                                smask &= smask - 1;
                                let cmd_id = (b << EXTRA_SHIFT) | s;
                                let c = &block.counters[s];
                                let t = entry(&mut rows, cmd_id);
                                t.calls = t
                                    .calls
                                    .saturating_add(c.hist0.load(Relaxed))
                                    .saturating_add(c.other_calls.load(Relaxed));
                                t.nanos = t
                                    .nanos
                                    .saturating_add(c.nanos.load(Relaxed))
                                    .saturating_add(clock::ticks_to_nanos(c.ticks.load(Relaxed)));
                                t.failures = t.failures.saturating_add(c.failures.load(Relaxed));
                                t.rejected = t.rejected.saturating_add(c.rejected.load(Relaxed));
                            }
                        }
                    }
                }
            }
        }
        if let Some(all) = self.counters.get() {
            for (index, slot) in all.iter().enumerate() {
                let Some(stripes) = slot.get() else { continue };
                let mut calls = 0_u64;
                let mut nanos = 0_u64;
                let mut failures = 0_u64;
                let mut rejected = 0_u64;
                for c in stripes.iter() {
                    calls = calls
                        .saturating_add(c.histogram[0].load(Relaxed))
                        .saturating_add(c.other_calls.load(Relaxed));
                    nanos = nanos.saturating_add(c.nanos.load(Relaxed));
                    failures = failures.saturating_add(c.failures.load(Relaxed));
                    rejected = rejected.saturating_add(c.rejected.load(Relaxed));
                }
                if calls != 0 || rejected != 0 {
                    let t = entry(&mut rows, index);
                    t.calls = t.calls.saturating_add(calls);
                    t.nanos = t.nanos.saturating_add(nanos);
                    t.failures = t.failures.saturating_add(failures);
                    t.rejected = t.rejected.saturating_add(rejected);
                }
            }
        }
        rows.sort_unstable_by_key(|(index, _)| *index);
        rows.into_iter()
            .filter_map(|(index, t)| {
                (t.calls != 0 || t.rejected != 0).then_some((catalog[index].display, t))
            })
            .collect()
    }

    fn totals(
        &self,
        histogram: bool,
        include: impl Fn(&str) -> bool,
    ) -> Vec<(&'static str, Totals)> {
        let catalog = names();
        let mut combined: Vec<(usize, Totals)> = Vec::new();
        fn entry<T: Default>(rows: &mut Vec<(usize, T)>, index: usize) -> &mut T {
            if let Some(pos) = rows.iter().position(|(id, _)| *id == index) {
                return &mut rows[pos].1;
            }
            rows.push((index, T::default()));
            &mut rows.last_mut().unwrap().1
        }
        {
            let locals = self.locals.lock().unwrap();
            let target_gen = self.reset_gen.load(Acquire);
            for &(index, ref retired) in &locals.retired {
                let name = catalog[index].display;
                if !include(name) {
                    continue;
                }
                retired.accumulate_into(entry(&mut combined, index), histogram);
            }
            for shard in &locals.shards {
                if shard.generation.load(Acquire) != target_gen {
                    continue;
                }
                let mut mask = shard.touched_fast.load(Acquire);
                while mask != 0 {
                    let i = mask.trailing_zeros() as usize;
                    mask &= mask - 1;
                    let index = usize::from(crate::engine::FAST_CMD_IDS[i]);
                    let name = catalog[index].display;
                    if !include(name) {
                        continue;
                    }
                    shard.fast[i].accumulate_into(entry(&mut combined, index), histogram);
                }
                if let Some(extra) = shard.extra.get() {
                    let mut extra_mask = shard.touched_extra.load(Acquire);
                    while extra_mask != 0 {
                        let b = extra_mask.trailing_zeros() as usize;
                        extra_mask &= extra_mask - 1;
                        if let Some(block) = extra[b].get() {
                            let mut smask = block.touched.load(Acquire);
                            while smask != 0 {
                                let s = smask.trailing_zeros() as usize;
                                smask &= smask - 1;
                                let index = (b << EXTRA_SHIFT) | s;
                                let name = catalog[index].display;
                                if !include(name) {
                                    continue;
                                }
                                block.counters[s]
                                    .accumulate_into(entry(&mut combined, index), histogram);
                            }
                        }
                    }
                }
            }
        }
        if let Some(all) = self.counters.get() {
            for (index, slot) in all.iter().enumerate() {
                let Some(stripes) = slot.get() else { continue };
                let name = catalog[index].display;
                if !include(name) {
                    continue;
                }
                let t = entry(&mut combined, index);
                for c in stripes.iter() {
                    let first = c.histogram[0].load(Relaxed);
                    t.calls = t
                        .calls
                        .saturating_add(first)
                        .saturating_add(c.other_calls.load(Relaxed));
                    t.nanos = t.nanos.saturating_add(c.nanos.load(Relaxed));
                    t.failures = t.failures.saturating_add(c.failures.load(Relaxed));
                    t.rejected = t.rejected.saturating_add(c.rejected.load(Relaxed));
                    if histogram {
                        t.histogram[0] = t.histogram[0].saturating_add(first);
                        for (to, from) in t.histogram[1..].iter_mut().zip(&c.histogram[1..]) {
                            *to = to.saturating_add(from.load(Relaxed));
                        }
                    }
                }
            }
        }
        combined.sort_unstable_by_key(|(index, _)| *index);
        combined
            .into_iter()
            .filter_map(|(index, t)| {
                (t.calls != 0 || t.rejected != 0).then_some((catalog[index].display, t))
            })
            .collect()
    }
    pub(crate) fn reset(&self) {
        {
            let mut locals = self.locals.lock().unwrap();
            self.reset_gen.fetch_add(1, SeqCst);
            locals.retired.clear();
        }
        if let Some(all) = self.counters.get() {
            for slot in all {
                if let Some(stripes) = slot.get() {
                    for c in stripes.iter() {
                        c.other_calls.store(0, Relaxed);
                        c.nanos.store(0, Relaxed);
                        c.failures.store(0, Relaxed);
                        c.rejected.store(0, Relaxed);
                        for bucket in &c.histogram {
                            bucket.store(0, Relaxed);
                        }
                    }
                }
            }
        }
        self.events.lock().unwrap().clear();
        self.errors.lock().unwrap().clear();
        self.errors_enabled.store(true, Relaxed);
        self.error_count.store(0, Relaxed);
        self.slow_count.store(0, Relaxed);
        self.slow_sum.store(0, Relaxed);
        self.slow_max.store(0, Relaxed);
        self.off_cpu_events.store(0, Relaxed);
    }
    pub(crate) fn info(&self, commands: bool, latency: bool, stats: bool) -> String {
        use std::fmt::Write;
        if !commands && !latency && !stats {
            return String::new();
        }
        let mut text = String::new();
        if stats && !commands && !latency {
            let calls = self.total_calls_only();
            let failures = self.error_count.load(Relaxed);
            let _ = write!(
                text,
                "# Stats\r\ntotal_commands_processed:{calls}\r\ntotal_error_replies:{failures}\r\n"
            );
            let _ = write!(
                text,
                "slowlog_commands_count:{}\r\nslowlog_commands_time_ms_max:{:.2}\r\nslowlog_commands_time_ms_sum:{:.2}\r\nslow_command_off_cpu_events:{}\r\n",
                self.slow_count.load(Relaxed),
                self.slow_max.load(Relaxed) as f64 / 1000.0,
                self.slow_sum.load(Relaxed) as f64 / 1000.0,
                self.off_cpu_events.load(Relaxed)
            );
            return text;
        }
        if !latency {
            let summaries = self.summaries();
            if stats {
                let calls = summaries.iter().map(|(_, t)| t.calls).sum::<u64>();
                let failures = self.error_count.load(Relaxed);
                let _ = write!(
                    text,
                    "# Stats\r\ntotal_commands_processed:{calls}\r\ntotal_error_replies:{failures}\r\n"
                );
                let _ = write!(
                    text,
                    "slowlog_commands_count:{}\r\nslowlog_commands_time_ms_max:{:.2}\r\nslowlog_commands_time_ms_sum:{:.2}\r\nslow_command_off_cpu_events:{}\r\n",
                    self.slow_count.load(Relaxed),
                    self.slow_max.load(Relaxed) as f64 / 1000.0,
                    self.slow_sum.load(Relaxed) as f64 / 1000.0,
                    self.off_cpu_events.load(Relaxed)
                );
            }
            if commands {
                text.push_str("# Commandstats\r\n");
                for (name, t) in &summaries {
                    let _ = write!(
                        text,
                        "cmdstat_{name}:calls={},usec={},usec_per_call={:.2},rejected_calls={},failed_calls={}\r\n",
                        t.calls,
                        t.nanos / 1000,
                        if t.calls == 0 {
                            0.0
                        } else {
                            t.nanos as f64 / 1000.0 / t.calls as f64
                        },
                        t.rejected,
                        t.failures
                    );
                }
            }
            return text;
        }
        let totals = self.totals(latency, |_| true);
        if stats {
            let calls = totals.iter().map(|(_, t)| t.calls).sum::<u64>();
            let failures = self.error_count.load(Relaxed);
            let _ = write!(
                text,
                "# Stats\r\ntotal_commands_processed:{calls}\r\ntotal_error_replies:{failures}\r\n"
            );
            let _ = write!(
                text,
                "slowlog_commands_count:{}\r\nslowlog_commands_time_ms_max:{:.2}\r\nslowlog_commands_time_ms_sum:{:.2}\r\nslow_command_off_cpu_events:{}\r\n",
                self.slow_count.load(Relaxed),
                self.slow_max.load(Relaxed) as f64 / 1000.0,
                self.slow_sum.load(Relaxed) as f64 / 1000.0,
                self.off_cpu_events.load(Relaxed)
            );
        }
        if commands {
            text.push_str("# Commandstats\r\n");
            for (name, t) in &totals {
                let _ = write!(
                    text,
                    "cmdstat_{name}:calls={},usec={},usec_per_call={:.2},rejected_calls={},failed_calls={}\r\n",
                    t.calls,
                    t.nanos / 1000,
                    if t.calls == 0 {
                        0.0
                    } else {
                        t.nanos as f64 / 1000.0 / t.calls as f64
                    },
                    t.rejected,
                    t.failures
                );
            }
        }
        if latency && self.tracking.load(Relaxed) {
            text.push_str("# Latencystats\r\n");
            let options = self.options();
            for (name, t) in &totals {
                let count = t.histogram.iter().sum::<u64>();
                if count == 0 {
                    continue;
                }
                let _ = write!(text, "latency_percentiles_usec_{name}:");
                for (i, p) in options.percentiles.iter().enumerate() {
                    if i != 0 {
                        text.push(',');
                    }
                    let wanted = ((*p / 100.0 * count as f64).ceil() as u64).max(1);
                    let mut sum = 0;
                    let bucket = t
                        .histogram
                        .iter()
                        .position(|v| {
                            sum += v;
                            sum >= wanted
                        })
                        .unwrap_or(BUCKETS - 1);
                    let _ = write!(text, "p{p}={}", upper(bucket));
                }
                text.push_str("\r\n");
            }
        }
        text
    }
    pub(crate) fn command(
        &self,
        args: Args<'_>,
        version: RespVersion,
        #[cfg(feature = "cluster")] cluster: Option<&crate::cluster::Cluster>,
        out: &mut Vec<u8>,
    ) -> bool {
        if [b"SLOWLOG".as_slice(), b"LATENCY", b"HOTKEYS"]
            .iter()
            .any(|name| args.at(0).eq_ignore_ascii_case(name))
            && !admit(args, out)
        {
            return true;
        }
        if args.at(0).eq_ignore_ascii_case(b"SLOWLOG") {
            self.slow_command(args, out);
            true
        } else if args.at(0).eq_ignore_ascii_case(b"LATENCY") {
            self.latency_command(args, version, out);
            true
        } else if args.at(0).eq_ignore_ascii_case(b"HOTKEYS") {
            self.hot_command(
                args,
                version,
                #[cfg(feature = "cluster")]
                cluster,
                out,
            );
            true
        } else {
            false
        }
    }
    fn slow_command(&self, a: Args<'_>, out: &mut Vec<u8>) {
        if a.len() < 2 {
            resp::wrong_arity(out, b"slowlog");
            return;
        }
        if a.at(1).eq_ignore_ascii_case(b"HELP") && a.len() == 2 {
            help("slowlog", out);
        } else if a.at(1).eq_ignore_ascii_case(b"RESET") && a.len() == 2 {
            self.slow.lock().unwrap().clear();
            out.extend_from_slice(resp::OK);
        } else if a.at(1).eq_ignore_ascii_case(b"LEN") && a.len() == 2 {
            resp::int(out, self.slow.lock().unwrap().len() as i64);
        } else if a.at(1).eq_ignore_ascii_case(b"GET") && (2..=3).contains(&a.len()) {
            let count = if a.len() == 2 {
                Some(10)
            } else {
                std::str::from_utf8(a.at(2))
                    .ok()
                    .and_then(|s| s.parse::<i64>().ok())
                    .filter(|v| *v >= -1)
            };
            let Some(count) = count else {
                resp::error(out, "-ERR count should be greater than or equal to -1");
                return;
            };
            let slow = self.slow.lock().unwrap();
            let n = if count == -1 {
                slow.len()
            } else {
                slow.len().min(count as usize)
            };
            array(out, n);
            for item in slow.iter().take(n) {
                array(out, 8);
                number(out, item.id);
                number(out, item.seconds);
                number(out, item.micros);
                array(out, item.args.len());
                for a in &item.args {
                    resp::bulk(out, Some(a));
                }
                resp::bulk(out, Some(&item.address));
                resp::bulk(out, Some(&item.name));
                number(out, item.argc as u64);
                number(out, item.cpu_micros);
            }
        } else {
            syntax(a, out);
        }
    }
    fn latency_command(&self, a: Args<'_>, v: RespVersion, out: &mut Vec<u8>) {
        if a.len() < 2 {
            resp::wrong_arity(out, b"latency");
            return;
        }
        let sub = a.at(1);
        if sub.eq_ignore_ascii_case(b"HELP") && a.len() == 2 {
            help("latency", out);
        } else if sub.eq_ignore_ascii_case(b"HISTOGRAM") {
            let mut rows = self.totals(true, |name| {
                a.len() == 2
                    || a.tail(2).any(|arg| {
                        arg.eq_ignore_ascii_case(name.as_bytes())
                            || name.as_bytes().get(arg.len()) == Some(&b'|')
                                && name.as_bytes()[..arg.len()].eq_ignore_ascii_case(arg)
                    })
            });
            rows.retain(|(_, t)| t.histogram.iter().any(|n| *n != 0));
            map(out, v, rows.len());
            for (name, t) in rows {
                resp::bulk(out, Some(name.as_bytes()));
                map(out, v, 2);
                label(out, "calls");
                number(out, t.histogram.iter().sum());
                label(out, "histogram_usec");
                map(out, v, t.histogram.iter().filter(|n| **n != 0).count());
                let mut count = 0;
                for (i, value) in t.histogram.iter().enumerate() {
                    if *value == 0 {
                        continue;
                    }
                    count += value;
                    number(out, upper(i));
                    number(out, count);
                }
            }
        } else if sub.eq_ignore_ascii_case(b"RESET") {
            let mut events = self.events.lock().unwrap();
            let n = if a.len() == 2 {
                let n = events.len();
                events.clear();
                n
            } else {
                a.tail(2)
                    .filter(|name| {
                        events
                            .remove(&String::from_utf8_lossy(name).into_owned())
                            .is_some()
                    })
                    .count()
            };
            resp::int(out, n as i64);
        } else if sub.eq_ignore_ascii_case(b"HISTORY") && a.len() == 3 {
            let events = self.events.lock().unwrap();
            let event = events.get(&String::from_utf8_lossy(a.at(2)).into_owned());
            array(out, event.map_or(0, |e| e.samples.len()));
            if let Some(event) = event {
                for (at, value) in &event.samples {
                    array(out, 2);
                    number(out, *at);
                    number(out, *value);
                }
            }
        } else if sub.eq_ignore_ascii_case(b"LATEST") && a.len() == 2 {
            let events = self.events.lock().unwrap();
            array(out, events.len());
            for (name, event) in events.iter() {
                let (at, value) = event.samples.back().copied().unwrap_or_default();
                array(out, 4);
                label(out, name);
                number(out, at);
                number(out, value);
                number(out, event.maximum);
            }
        } else if sub.eq_ignore_ascii_case(b"GRAPH") && a.len() == 3 {
            let events = self.events.lock().unwrap();
            if let Some(event) = events.get(&String::from_utf8_lossy(a.at(2)).into_owned()) {
                let name = String::from_utf8_lossy(a.at(2));
                let min = event.samples.iter().map(|(_, v)| *v).min().unwrap_or(0);
                let max = event.samples.iter().map(|(_, v)| *v).max().unwrap_or(0);
                let mut graph = format!(
                    "{name} - high {max} ms, low {min} ms (all time high {} ms)\n",
                    event.maximum
                );
                for (_, value) in &event.samples {
                    let height = if max == min {
                        1
                    } else {
                        1 + value.saturating_sub(min) * 7 / (max - min)
                    };
                    graph.push(char::from(b'0' + height as u8));
                }
                graph.push('\n');
                crate::client::text_reply(out, graph.as_bytes(), v);
            } else {
                resp::error(
                    out,
                    &format!(
                        "-ERR No samples available for event '{}'",
                        String::from_utf8_lossy(a.at(2))
                    ),
                );
            }
        } else if sub.eq_ignore_ascii_case(b"DOCTOR") && a.len() == 2 {
            let events = self.events.lock().unwrap();
            let text = if events.is_empty() {
                if self.latency_ms.load(Relaxed) == 0 {
                    "I'm sorry, Dave, I can't do that. Latency monitoring is disabled in this Redis instance. You may use \"CONFIG SET latency-monitor-threshold <milliseconds>.\" in order to enable it. If we weren't in a deep space mission I'd suggest to take a look at https://redis.io/docs/latest/operate/oss_and_stack/management/optimization/latency-monitor.\n".into()
                } else {
                    "Dave, no latency spike was observed during the lifetime of this Redis instance, not in the slightest bit. I honestly think you ought to sit down calmly, take a stress pill, and think things over.\n".into()
                }
            } else {
                events
                    .iter()
                    .map(|(name, e)| {
                        format!(
                            "{name}: {} recorded seconds; latest {} ms; maximum {} ms.\n",
                            e.samples.len(),
                            e.samples.back().map_or(0, |(_, v)| *v),
                            e.maximum
                        )
                    })
                    .collect::<String>()
            };
            crate::client::text_reply(out, text.as_bytes(), v);
        } else {
            syntax(a, out);
        }
    }
}
fn upper(bucket: usize) -> u64 {
    if bucket + 1 >= BUCKETS {
        i64::MAX as u64
    } else {
        (1u64 << (bucket + 1)) - 1
    }
}
fn unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u128::from(u64::MAX)) as u64
}
fn number(out: &mut Vec<u8>, value: u64) {
    resp::int(out, value.min(i64::MAX as u64) as i64);
}
fn array(out: &mut Vec<u8>, n: usize) {
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', n as i64));
}
fn map(out: &mut Vec<u8>, v: RespVersion, n: usize) {
    out.extend_from_slice(resp::numeric_line(
        &mut [0; 24],
        if v == RespVersion::Resp3 { b'%' } else { b'*' },
        (if v == RespVersion::Resp3 { n } else { n * 2 }) as i64,
    ));
}
fn label(out: &mut Vec<u8>, text: &str) {
    resp::bulk(out, Some(text.as_bytes()));
}
pub(crate) fn help(name: &str, out: &mut Vec<u8>) {
    let all: BTreeMap<String, Vec<String>> =
        serde_json::from_str(include_str!("diagnostics/help.json")).expect("diagnostic help");
    let lines = &all[name];
    array(out, lines.len());
    for line in lines {
        out.extend_from_slice(b"+");
        out.extend_from_slice(line.as_bytes());
        out.extend_from_slice(b"\r\n");
    }
}
fn syntax(a: Args<'_>, out: &mut Vec<u8>) {
    resp::error(
        out,
        &format!(
            "-ERR unknown subcommand '{}' or wrong number of arguments for '{}'. Try {} HELP.",
            String::from_utf8_lossy(a.get(1).unwrap_or_default()),
            String::from_utf8_lossy(a.at(0)).to_ascii_lowercase(),
            String::from_utf8_lossy(a.at(0)).to_ascii_uppercase()
        ),
    );
}
pub(crate) fn admit(a: Args<'_>, out: &mut Vec<u8>) -> bool {
    if a.len() < 2 {
        resp::wrong_arity(out, a.at(0));
        return false;
    }
    let Some((_, metadata)) = crate::commands::metadata::resolve(a) else {
        return true;
    };
    let name = metadata.lookup;
    if !name.contains('|') {
        resp::error(
            out,
            &format!(
                "-ERR unknown subcommand '{}'. Try {} HELP.",
                String::from_utf8_lossy(a.at(1)),
                String::from_utf8_lossy(a.at(0)).to_ascii_uppercase()
            ),
        );
        return false;
    }
    let arity = metadata.arity;
    if (arity > 0 && a.len() != arity as usize)
        || (arity < 0 && a.len() < arity.unsigned_abs() as usize)
    {
        resp::wrong_arity(out, name.as_bytes());
        return false;
    }
    true
}

pub(crate) fn monitored() -> bool {
    CONTEXT.with_borrow(|context| {
        context
            .as_ref()
            .is_some_and(|context| context.stats().monitors.active())
    })
}
pub(crate) fn monitor_event(args: Args<'_>, database: Option<u64>) {
    CONTEXT.with_borrow(|context| {
        if let Some(context) = context {
            context
                .stats()
                .monitors
                .feed(&context.record, args, database);
        }
    });
}

#[test]
fn slow_log_uses_the_current_limit_at_publication() {
    let stats = Stats::default();
    let limit = |slow_len| {
        stats.configure(Options {
            slow_len,
            ..Options::default()
        })
    };
    let client = Record::new(1);
    let log = || {
        stats.slow_entry(
            &client,
            Args::from_spans(b"GETk", &[(0, 3), (3, 4)]),
            1,
            None,
        )
    };
    limit(2);
    log();
    log();
    let capacity = stats.slow.lock().unwrap().capacity();
    limit(capacity);
    for _ in 2..capacity {
        log();
    }
    log();
    let delayed = {
        let mut entries = stats.slow.lock().unwrap();
        assert_eq!(entries.len(), capacity);
        assert_eq!(entries.capacity(), capacity);
        assert!(entries.front().unwrap().id > entries.back().unwrap().id);
        entries.pop_front().unwrap()
    };
    // An admitted command can reach publication after another client has
    // changed the limit. The old entry must not repopulate a disabled log.
    limit(0);
    stats.retain_slow(delayed);
    assert!(stats.slow.lock().unwrap().is_empty());
    limit(1);
    log();
    log();
    assert_eq!(stats.slow.lock().unwrap().len(), 1);
}

#[test]
fn registered_observation_restores_its_owner_and_releases_it_with_the_client() {
    fn scope(registry: &Registry, record: &Arc<Record>) -> Scope {
        enter(
            registry,
            record,
            #[cfg(feature = "cluster")]
            &None,
        )
    }
    fn check(registry: &Registry) {
        CONTEXT.with_borrow(|ctx| {
            assert!(std::ptr::eq(
                ctx.as_ref().unwrap().stats(),
                registry.diagnostics.as_ref()
            ));
        });
    }
    let home = Registry::default();
    let other = Registry::default();
    let client = Record::new(123);
    let weak = Arc::downgrade(&home.diagnostics);
    {
        let _guard = scope(&other, &client);
        home.register(&client);
        check(&other);
    }
    let owners = Arc::strong_count(&home.diagnostics);
    {
        let _guard = scope(&home, &client);
        assert_eq!(Arc::strong_count(&home.diagnostics), owners);
        let inspected = Cell::new(false);
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _nested = scope(&other, &client);
            check(&other);
            inspected.set(true);
            panic!("unwind nested observation");
        }));
        assert!(result.is_err() && inspected.get());
        check(&home);
    }
    assert!(CONTEXT.with_borrow(Option::is_none));
    drop(home);
    assert!(weak.upgrade().is_some());
    drop(client);
    assert!(weak.upgrade().is_none());
}

#[test]
fn calls_include_untracked_intervals_without_reconstructing_latency() {
    let stats = Stats::default();
    let client = Record::new(1);
    let args = Args::from_spans(b"GETk", &[(0, 3), (3, 4)]);
    let tracking = |enabled| {
        stats.configure(Options {
            tracking: enabled,
            slow_us: -1,
            ..Options::default()
        })
    };
    let observe = |ns, reply: &[u8]| {
        stats.record(
            &client,
            args,
            Duration::from_nanos(ns),
            reply,
            0,
            true,
            None,
        )
    };
    tracking(true);
    for ns in [0, 999, 1_999, 2_000, 3_999, 4_000, (1_u64 << 32) * 1000] {
        observe(ns, b"+OK\r\n");
    }
    tracking(false);
    observe(10, b"-ERR failure\r\n");
    observe(5_000, b"+OK\r\n");
    stats.reject(args, b"-ERR denied\r\n");
    tracking(true);
    observe(17, b"+OK\r\n");
    for with_histogram in [false, true] {
        let rows = stats.totals(with_histogram, |name| name == "get");
        let t = &rows[0].1;
        assert_eq!((t.calls, t.failures, t.rejected), (10, 1, 1));
        assert_eq!(t.nanos, (1_u64 << 32) * 1000 + 18_024);
        if with_histogram {
            assert_eq!(t.histogram[..3], [4, 2, 1]);
            assert_eq!(t.histogram[BUCKETS - 1], 1);
            assert_eq!(t.histogram.iter().sum::<u64>(), 8);
        }
    }
    stats.reset();
    assert!(stats.totals(true, |_| true).is_empty());
}

#[test]
fn short_observations_still_honor_slowlog_events_and_hotkeys() {
    let client = Record::new(1);
    let args = Args::Borrowed(&[b"GET", b"key"]);
    let stats = Stats::default();
    let record = |ns| {
        stats.record(
            &client,
            args,
            Duration::from_nanos(ns),
            b"$-1\r\n",
            0,
            true,
            None,
        )
    };
    for (slow_us, count) in [(-1, 0), (0, 4), (1, 3), (2, 1)] {
        stats.reset();
        let retained = stats.slow.lock().unwrap().len();
        stats.configure(Options {
            slow_us,
            latency_ms: 1,
            ..Options::default()
        });
        for ns in [999, 1_000, 1_999, 2_000] {
            record(ns);
        }
        assert_eq!(stats.slow.lock().unwrap().len(), retained + count);
        record(999_999);
        assert!(stats.events.lock().unwrap().is_empty());
        record(1_000_000);
        assert_eq!(stats.events.lock().unwrap()["command"].maximum, 1);
    }

    stats.configure(Options::default());
    let hot = |args: &[&[u8]]| {
        let mut out = Vec::new();
        stats.hot_command(
            Args::Borrowed(args),
            RespVersion::Resp2,
            #[cfg(feature = "cluster")]
            None,
            &mut out,
        );
        out
    };
    assert_eq!(
        hot(&[b"HOTKEYS", b"START", b"METRICS", b"1", b"NET"]),
        b"+OK\r\n"
    );
    record(999);
    let result = hot(&[b"HOTKEYS", b"GET"]);
    assert!(result.windows(9).any(|w| w == b"$3\r\nkey\r\n"));
}

#[test]
fn embedded_observer_lends_one_owner_and_restores_it_on_unwind() {
    use crate::session::Waiters;
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<crate::EmbeddedConnection>();
    let home = Waiters::default();
    let outer = Registry::default();
    let client = Record::new(1);
    let _slot = home.clients.register_embedded(&client);
    let mut owner = Binding::registered(&home, &client);
    let scope = enter(
        &outer,
        &client,
        #[cfg(feature = "cluster")]
        &None,
    );
    CPU.set(Some(cpu::Sample { micros: 123 }));
    let count = Arc::strong_count(&client);
    let inspect = |stats: &Arc<Stats>| {
        CONTEXT.with_borrow(|ctx| {
            let context = ctx.as_ref().unwrap();
            assert!(std::ptr::eq(context.stats(), stats.as_ref()));
            assert!(Arc::ptr_eq(&context.record, &client));
            assert_eq!(Arc::strong_count(&client), count);
        })
    };
    let args = Args::Borrowed(&[b"GET", b"k"]);
    let probe = Probe::start(args);
    let visited = Cell::new(false);
    let abandoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _scope = owner.enter();
        inspect(&home.clients.diagnostics);
        assert!(ACTIVE.get().is_none());
        assert!(CPU.get().is_none());
        CPU.set(Some(cpu::Sample { micros: 890 }));
        let _nested = Probe::start(args);
        visited.set(true);
        panic!("abandon inner command");
    }));
    assert!(abandoned.is_err() && visited.get());
    assert_eq!(CPU.get().unwrap().micros, 123);
    inspect(&outer.diagnostics);
    assert!(ACTIVE.get().is_some());
    std::thread::scope(|threads| {
        threads
            .spawn(|| {
                assert!(CONTEXT.with_borrow(Option::is_none));
                {
                    let _scope = owner.enter();
                    inspect(&home.clients.diagnostics);
                    assert!(ACTIVE.get().is_none());
                }
                assert!(CONTEXT.with_borrow(Option::is_none));
            })
            .join()
            .unwrap();
    });
    assert!(Arc::ptr_eq(&owner.0.as_ref().unwrap().record, &client));
    inspect(&outer.diagnostics);
    drop(probe);
    drop(scope);
    assert!(CPU.get().is_none());
    assert!(CONTEXT.with_borrow(Option::is_none));
}

#[test]
fn slow_command_refreshes_turn_cpu_sample_for_subsequent_commands() {
    let stats = Arc::new(Stats::default());
    let client = Record::new(1);
    let args = Args::Borrowed(&[b"GET", b"k"]);
    let start = cpu::Sample { micros: 0 };
    // Simulate a >= 10ms slow command: record_fast_nanos must return the fresh
    // post-command CPU sample so a subsequent command in the same reactor turn
    // does not inherit the first command's CPU usage.
    let fresh = stats.record_fast_nanos(
        crate::engine::FastCmd::Get,
        15_000_000,
        args,
        b"$1\r\nv\r\n",
        0,
        &client,
        Some(start),
    );
    let fresh = fresh.expect("slow command should return refreshed CPU sample");
    assert_eq!(latest_cpu_sample(), Some(fresh));
    // A subsequent 15ms off-CPU command starting from `fresh` must record an
    // off_cpu_events increment because elapsed CPU since `fresh` is ~0.
    let before = stats.off_cpu_events.load(Relaxed);
    let _ = stats.record_fast_nanos(
        crate::engine::FastCmd::Get,
        15_000_000,
        args,
        b"$1\r\nv\r\n",
        0,
        &client,
        Some(fresh),
    );
    assert!(stats.off_cpu_events.load(Relaxed) > before);
}
