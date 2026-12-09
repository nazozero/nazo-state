//! Command observations belong to the server instance. The usual path writes
//! one thread-selected counter stripe; slow-log arguments are copied only after
//! the configured duration is reached. No process-global allocator is changed.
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
    static ACTIVE: Cell<Option<(usize,usize)>> = const { Cell::new(None) };
    static LOOKUP: RefCell<Lookup> = RefCell::new(Lookup::default());
}
struct Context {
    record: Arc<Record>,
    stats: Arc<Stats>,
}
pub(crate) struct Scope {
    previous: Option<Context>,
    active: Option<(usize, usize)>,
}
impl Drop for Scope {
    fn drop(&mut self) {
        CONTEXT.with(|s| *s.borrow_mut() = self.previous.take());
        ACTIVE.set(self.active);
    }
}
pub(crate) fn enter(registry: &Registry, record: &Arc<Record>) -> Scope {
    let next = Context {
        record: record.clone(),
        stats: registry.diagnostics.clone(),
    };
    Scope {
        previous: CONTEXT.with(|s| s.borrow_mut().replace(next)),
        active: ACTIVE.replace(None),
    }
}

/// Engine dispatch can be nested under the same wire command. Only the owner
/// measures that command; a Lua/EXEC child has a distinct argument vector.
pub(crate) struct Probe {
    start: Option<Instant>,
    previous: Option<(usize, usize)>,
}
impl Probe {
    #[inline]
    pub(crate) fn start(args: Args<'_>) -> Self {
        let key = (args.at(0).as_ptr() as usize, args.len());
        let previous = ACTIVE.get();
        let enabled = previous != Some(key) && CONTEXT.with(|s| s.borrow().is_some());
        if enabled {
            ACTIVE.set(Some(key));
        }
        Self {
            start: enabled.then(Instant::now),
            previous,
        }
    }
    pub(crate) fn finish(mut self, args: Args<'_>, reply: &[u8], extra_bytes: usize) {
        if let Some(start) = self.start.take() {
            let duration = start.elapsed();
            CONTEXT.with(|context| {
                if let Some(context) = context.borrow().as_ref() {
                    context
                        .stats
                        .record(&context.record, args, duration, reply, extra_bytes);
                }
            });
            ACTIVE.set(self.previous);
        }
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
pub(crate) struct Children(Option<(usize, usize)>);
impl Children {
    pub(crate) fn enter() -> Self {
        Self(ACTIVE.replace(None))
    }
}
impl Drop for Children {
    fn drop(&mut self) {
        ACTIVE.set(self.0);
    }
}

#[derive(Default)]
struct Lookup {
    verb: Vec<u8>,
    sub: Vec<u8>,
    family: bool,
    index: Option<usize>,
}
fn names() -> &'static Vec<(&'static str, bool)> {
    static NAMES: OnceLock<Vec<(&'static str, bool)>> = OnceLock::new();
    NAMES.get_or_init(|| {
        crate::commands::acl_commands()
            .iter()
            .map(|(name, row)| {
                (
                    name.as_str(),
                    row[2]
                        .as_array()
                        .is_some_and(|v| v.iter().any(|f| f == "skip_slowlog")),
                )
            })
            .collect()
    })
}
fn command_index(args: Args<'_>) -> Option<usize> {
    LOOKUP.with(|cache| {
        let mut cache = cache.borrow_mut();
        if cache.verb.eq_ignore_ascii_case(args.at(0))
            && (!cache.family
                || cache
                    .sub
                    .eq_ignore_ascii_case(args.get(1).unwrap_or_default()))
        {
            return cache.index;
        }
        let (name, row) = crate::commands::acl_metadata(args)?;
        let index = names()
            .binary_search_by_key(&name.as_str(), |(name, _)| *name)
            .ok()?;
        // Unknown arbitrarily long command names do not grow observation state.
        if args.at(0).len() <= 128 && args.get(1).is_none_or(|v| v.len() <= 128) {
            cache.verb.clear();
            cache.verb.extend_from_slice(args.at(0));
            cache.family = name.contains('|')
                || row
                    .get(9)
                    .and_then(|v| v.as_array())
                    .is_some_and(|v| !v.is_empty());
            cache.sub.clear();
            if cache.family {
                cache.sub.extend_from_slice(args.get(1).unwrap_or_default());
            }
            cache.index = Some(index);
        }
        Some(index)
    })
}
struct Counter {
    calls: AtomicU64,
    nanos: AtomicU64,
    failures: AtomicU64,
    histogram: [AtomicU64; BUCKETS],
}
impl Default for Counter {
    fn default() -> Self {
        Self {
            calls: AtomicU64::new(0),
            nanos: AtomicU64::new(0),
            failures: AtomicU64::new(0),
            histogram: std::array::from_fn(|_| AtomicU64::new(0)),
        }
    }
}
#[derive(Default)]
struct Totals {
    calls: u64,
    nanos: u64,
    failures: u64,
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
        }
    }
}
pub(crate) static INITIAL: OnceLock<Options> = OnceLock::new();
impl Options {
    pub(crate) fn rows(&self) -> Vec<(&'static [u8], Vec<u8>)> {
        [
            ("slowlog-log-slower-than", self.slow_us.to_string()),
            ("slowlog-max-len", self.slow_len.to_string()),
            ("slowlog-max-argc", self.slow_argc.to_string()),
            ("slowlog-max-string-len", self.slow_string.to_string()),
            ("latency-monitor-threshold", self.latency_ms.to_string()),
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
            b"slowlog-max-argc" => {
                crate::config::integer(value, 1, 1024, false).map(|v| self.slow_argc = v as usize)
            }
            b"slowlog-max-string-len" => crate::config::integer(value, 1, 1024 * 1024, false)
                .map(|v| self.slow_string = v as usize),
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
            b"latency-tracking-info-percentiles" => {
                let values = std::str::from_utf8(value).ok().map(|s| {
                    s.split_whitespace()
                        .map(str::parse::<f64>)
                        .collect::<Result<Vec<_>, _>>()
                });
                match values {
                    Some(Ok(values))
                        if !values.is_empty()
                            && values
                                .iter()
                                .all(|v| v.is_finite() && *v >= 0.0 && *v <= 100.0) =>
                    {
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
}
#[derive(Default)]
struct Event {
    samples: VecDeque<(u64, u64)>,
    maximum: u64,
}
pub(crate) struct Stats {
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
}
impl Default for Stats {
    fn default() -> Self {
        let o = INITIAL.get().cloned().unwrap_or_default();
        Self {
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
        }
    }
}
impl Stats {
    pub(crate) fn options(&self) -> Options {
        self.options.lock().unwrap().clone()
    }
    pub(crate) fn configure(&self, options: Options) {
        self.slow_us.store(options.slow_us, Relaxed);
        self.slow_len.store(options.slow_len, Relaxed);
        self.latency_ms.store(options.latency_ms, Relaxed);
        self.tracking.store(options.tracking, Relaxed);
        self.slow.lock().unwrap().truncate(options.slow_len);
        *self.options.lock().unwrap() = options;
    }
    fn record(
        &self,
        client: &Record,
        args: Args<'_>,
        duration: Duration,
        reply: &[u8],
        extra: usize,
    ) {
        let Some(index) = command_index(args) else {
            return;
        };
        let counters = self
            .counters
            .get_or_init(|| (0..names().len()).map(|_| OnceLock::new()).collect());
        let stripes =
            counters[index].get_or_init(|| Box::new(std::array::from_fn(|_| Counter::default())));
        let micros = duration.as_micros().min(u128::from(u64::MAX)) as u64;
        STRIPE.with(|stripe| {
            let c = &stripes[*stripe];
            c.calls.fetch_add(1, Relaxed);
            c.nanos.fetch_add(
                duration.as_nanos().min(u128::from(u64::MAX)) as u64,
                Relaxed,
            );
            if reply.first() == Some(&b'-') {
                c.failures.fetch_add(1, Relaxed);
            }
            if self.tracking.load(Relaxed) {
                let bucket = (64 - micros.max(1).leading_zeros()) as usize - 1;
                c.histogram[bucket.min(BUCKETS - 1)].fetch_add(1, Relaxed);
            }
        });
        let threshold = self.slow_us.load(Relaxed);
        if !names()[index].1
            && threshold >= 0
            && micros >= threshold as u64
            && self.slow_len.load(Relaxed) != 0
        {
            let options = self.options.lock().unwrap().clone();
            let argc = args.len().min(options.slow_argc);
            let retained = (0..argc)
                .map(|i| {
                    if i + 1 == argc && argc < args.len() {
                        return format!("... ({} more arguments)", args.len() - argc + 1)
                            .into_bytes();
                    }
                    let raw = args.at(i);
                    // Authentication material must never enter a retained command log.
                    if (args.at(0).eq_ignore_ascii_case(b"AUTH") && i > 0)
                        || (args.at(0).eq_ignore_ascii_case(b"HELLO")
                            && i > 0
                            && args.tail(1).any(|v| v.eq_ignore_ascii_case(b"AUTH")))
                        || (args.at(0).eq_ignore_ascii_case(b"ACL")
                            && args.at(1).eq_ignore_ascii_case(b"SETUSER")
                            && i >= 3)
                        || (args.at(0).eq_ignore_ascii_case(b"CONFIG")
                            && i > 2
                            && args.at(i - 1).eq_ignore_ascii_case(b"requirepass"))
                    {
                        return b"(redacted)".to_vec();
                    }
                    let mut bytes = raw[..raw.len().min(options.slow_string)].to_vec();
                    if raw.len() > options.slow_string {
                        bytes.extend_from_slice(
                            format!("... ({} more bytes)", raw.len() - options.slow_string)
                                .as_bytes(),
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
            };
            let mut slow = self.slow.lock().unwrap();
            slow.push_front(entry);
            slow.truncate(options.slow_len);
        }
        let threshold = self.latency_ms.load(Relaxed);
        if threshold != 0 && micros / 1000 >= threshold {
            self.event("command", micros / 1000);
        }
        if self.hot_active.load(Relaxed) {
            self.note_hot(args, micros, reply.len().saturating_add(extra));
        }
    }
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
    fn totals(&self) -> Vec<(&'static str, Totals)> {
        let Some(all) = self.counters.get() else {
            return Vec::new();
        };
        let mut totals = Vec::new();
        for (index, slot) in all.iter().enumerate() {
            let Some(stripes) = slot.get() else { continue };
            let mut t = Totals::default();
            for c in stripes.iter() {
                t.calls = t.calls.saturating_add(c.calls.load(Relaxed));
                t.nanos = t.nanos.saturating_add(c.nanos.load(Relaxed));
                t.failures = t.failures.saturating_add(c.failures.load(Relaxed));
                for (to, from) in t.histogram.iter_mut().zip(&c.histogram) {
                    *to = to.saturating_add(from.load(Relaxed));
                }
            }
            if t.calls != 0 {
                totals.push((names()[index].0, t));
            }
        }
        totals
    }
    pub(crate) fn reset(&self) {
        if let Some(all) = self.counters.get() {
            for slot in all {
                if let Some(stripes) = slot.get() {
                    for c in stripes.iter() {
                        c.calls.store(0, Relaxed);
                        c.nanos.store(0, Relaxed);
                        c.failures.store(0, Relaxed);
                        for bucket in &c.histogram {
                            bucket.store(0, Relaxed);
                        }
                    }
                }
            }
        }
        self.events.lock().unwrap().clear();
    }
    pub(crate) fn info(&self, commands: bool, latency: bool, stats: bool) -> String {
        use std::fmt::Write;
        let totals = self.totals();
        let mut text = String::new();
        if stats {
            let calls = totals.iter().map(|(_, t)| t.calls).sum::<u64>();
            let failures = totals.iter().map(|(_, t)| t.failures).sum::<u64>();
            let _ = write!(
                text,
                "# Stats\r\ntotal_commands_processed:{calls}\r\ntotal_error_replies:{failures}\r\n"
            );
        }
        if commands {
            text.push_str("# Commandstats\r\n");
            for (name, t) in &totals {
                let _ = write!(
                    text,
                    "cmdstat_{name}:calls={},usec={},usec_per_call={:.2},rejected_calls=0,failed_calls={}\r\n",
                    t.calls,
                    t.nanos / 1000,
                    t.nanos as f64 / 1000.0 / t.calls as f64,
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
        cluster: Option<&crate::cluster::Cluster>,
        out: &mut Vec<u8>,
    ) -> bool {
        if args.at(0).eq_ignore_ascii_case(b"SLOWLOG") {
            self.slow_command(args, out);
            true
        } else if args.at(0).eq_ignore_ascii_case(b"LATENCY") {
            self.latency_command(args, version, out);
            true
        } else if args.at(0).eq_ignore_ascii_case(b"HOTKEYS") {
            self.hot_command(args, version, cluster, out);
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
                resp::int(out, 0);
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
            let totals = self.totals();
            let rows = totals
                .iter()
                .filter(|(name, t)| {
                    t.histogram.iter().any(|n| *n != 0)
                        && (a.len() == 2
                            || a.tail(2).any(|arg| {
                                arg.eq_ignore_ascii_case(name.as_bytes())
                                    || name
                                        .strip_prefix(&format!(
                                            "{}|",
                                            String::from_utf8_lossy(arg).to_ascii_lowercase()
                                        ))
                                        .is_some()
                            }))
                })
                .collect::<Vec<_>>();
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
                    "I'm sorry, Dave, I can't do that. Latency monitoring is disabled in this Redis instance. You may use \"CONFIG SET latency-monitor-threshold <milliseconds>.\" in order to enable it. If we weren't in a deep space mission I'd suggest to take a look at https://redis.io/topics/latency-monitor.\n".into()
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
fn help(name: &str, out: &mut Vec<u8>) {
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
