//! Command observations belong to the server instance. The usual path writes
//! one thread-selected counter stripe; slow-log arguments are copied only after
//! the configured duration is reached. No process-global allocator is changed.
mod cpu;
pub(super) use cpu::Window;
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
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering::Relaxed},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const STRIPES: usize = 16;
const BUCKETS: usize = 32;
static NEXT_STRIPE: AtomicUsize = AtomicUsize::new(0);
thread_local! {
    static STRIPE: usize = NEXT_STRIPE.fetch_add(1, Relaxed) % STRIPES;
    static CONTEXT: RefCell<Option<Context>> = const { RefCell::new(None) };
    static CPU: Cell<Option<cpu::Sample>> = const { Cell::new(None) };
    static ACTIVE: Cell<Option<Active>> = const { Cell::new(None) };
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
    pub(crate) monitors: crate::client::monitor::Hub,
    counters: OnceLock<Vec<OnceLock<Box<[Counter; STRIPES]>>>>,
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
        Self {
            monitors: Default::default(),
            counters: OnceLock::new(),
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
        *self.options.lock().unwrap() = options;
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
    ) {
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
    fn reject(&self, args: Args<'_>, reply: &[u8]) {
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
    fn totals(
        &self,
        histogram: bool,
        include: impl Fn(&str) -> bool,
    ) -> Vec<(&'static str, Totals)> {
        let Some(all) = self.counters.get() else {
            return Vec::new();
        };
        let mut totals = Vec::new();
        for (index, slot) in all.iter().enumerate() {
            let Some(stripes) = slot.get() else { continue };
            let name = names()[index].display;
            if !include(name) {
                continue;
            }
            let mut t = Totals::default();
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
            if t.calls != 0 || t.rejected != 0 {
                totals.push((name, t));
            }
        }
        totals
    }
    pub(crate) fn reset(&self) {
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
        let totals = self.totals(latency, |_| true);
        let mut text = String::new();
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
