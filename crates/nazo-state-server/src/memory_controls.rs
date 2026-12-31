//! Server memory policy over the store's committed allocation accounting.
//! A disabled limit performs one atomic load; pressure uses bounded sampling
//! and the normal atomic mutation / replication publication paths.
#[cfg(test)]
#[path = "../tests/unit/memory_controls/initialization_tests.rs"]
mod initialization_tests;

use crate::{
    engine::Engine,
    resp::{self, Args},
    resp_codec::RespVersion,
    session::Waiters,
};
use nazo_state::{AccessConfig, AccessMode, MemoryUsage};

use std::{
    io,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

#[cfg(feature = "lua")]
thread_local! {
    static SCRIPT_OOM: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[derive(Default)]
pub(crate) struct Pressure {
    oom: bool,
    #[cfg(feature = "lua")]
    previous_oom: bool,
    thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl Pressure {
    pub(crate) fn enter(oom: bool) -> Self {
        Self {
            oom,
            #[cfg(feature = "lua")]
            previous_oom: oom && SCRIPT_OOM.with(|state| state.replace(true)),
            thread: Default::default(),
        }
    }
    pub(crate) fn oom(&self) -> bool {
        self.oom
    }
    #[cfg(feature = "lua")]
    pub(crate) fn script_oom() -> bool {
        SCRIPT_OOM.with(std::cell::Cell::get)
    }
}
#[cfg(feature = "lua")]
impl Drop for Pressure {
    fn drop(&mut self) {
        if self.oom {
            SCRIPT_OOM.with(|state| state.set(self.previous_oom));
        }
    }
}

const POLICIES: &[&str] = &[
    "volatile-lru",
    "volatile-lfu",
    "volatile-random",
    "volatile-ttl",
    "volatile-lrm",
    "allkeys-lru",
    "allkeys-lfu",
    "allkeys-random",
    "allkeys-lrm",
    "noeviction",
];
#[derive(Clone)]
pub(crate) struct Options {
    pub limit: usize,
    pub policy: String,
    pub samples: usize,
    pub tenacity: u32,
    pub lfu_log_factor: u32,
    pub lfu_decay_minutes: u32,
    #[cfg(feature = "replication")]
    pub replica_ignore: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            limit: 0,
            policy: "noeviction".into(),
            samples: 5,
            tenacity: 10,
            lfu_log_factor: 10,
            lfu_decay_minutes: 1,
            #[cfg(feature = "replication")]
            replica_ignore: true,
        }
    }
}
pub(crate) static INITIAL: OnceLock<Options> = OnceLock::new();
impl Options {
    #[cfg(feature = "disk")]
    pub(crate) fn validate_disk(&self) -> io::Result<()> {
        if self.limit != 0 || self.policy != "noeviction" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "disk storage uses a cache budget and does not evict keys",
            ));
        }
        Ok(())
    }

    pub(crate) fn rows(&self) -> Vec<(&'static [u8], Vec<u8>)> {
        [
            ("maxmemory", self.limit.to_string()),
            ("maxmemory-policy", self.policy.clone()),
            ("maxmemory-samples", self.samples.to_string()),
            ("maxmemory-eviction-tenacity", self.tenacity.to_string()),
            ("lfu-log-factor", self.lfu_log_factor.to_string()),
            ("lfu-decay-time", self.lfu_decay_minutes.to_string()),
            #[cfg(feature = "replication")]
            (
                "replica-ignore-maxmemory",
                if self.replica_ignore { "yes" } else { "no" }.into(),
            ),
            #[cfg(feature = "replication")]
            (
                "slave-ignore-maxmemory",
                if self.replica_ignore { "yes" } else { "no" }.into(),
            ),
        ]
        .into_iter()
        .map(|(k, v)| (k.as_bytes(), v.into_bytes()))
        .collect()
    }
    pub(crate) fn set(&mut self, name: &[u8], value: &[u8]) -> Option<Result<(), String>> {
        Some(match name {
            b"maxmemory" => crate::config::integer(value, 0, isize::MAX as u64, true)
                .map_err(|_| "argument must be a memory value".to_owned())
                .map(|v| self.limit = v as usize),
            b"maxmemory-policy" => {
                if let Some(policy) = POLICIES
                    .iter()
                    .find(|p| value.eq_ignore_ascii_case(p.as_bytes()))
                {
                    self.policy = policy.to_string();
                    Ok(())
                } else {
                    Err(format!(
                        "argument(s) must be one of the following: {}",
                        POLICIES.join(", ")
                    ))
                }
            }
            b"maxmemory-samples" => {
                crate::config::integer(value, 1, 64, false).map(|v| self.samples = v as usize)
            }
            b"maxmemory-eviction-tenacity" => {
                crate::config::integer(value, 0, 100, false).map(|v| self.tenacity = v as u32)
            }
            b"lfu-log-factor" => crate::config::integer(value, 0, i32::MAX as u64, false)
                .map(|v| self.lfu_log_factor = v as u32),
            b"lfu-decay-time" => crate::config::integer(value, 0, i32::MAX as u64, false)
                .map(|v| self.lfu_decay_minutes = v as u32),
            #[cfg(feature = "replication")]
            b"replica-ignore-maxmemory" | b"slave-ignore-maxmemory" => {
                if value.eq_ignore_ascii_case(b"yes") || value.eq_ignore_ascii_case(b"no") {
                    self.replica_ignore = value.eq_ignore_ascii_case(b"yes");
                    Ok(())
                } else {
                    Err("argument must be 'yes' or 'no'".into())
                }
            }
            _ => return None,
        })
    }
    fn access(&self) -> AccessConfig {
        AccessConfig {
            mode: if self.policy.ends_with("-lfu") {
                AccessMode::Lfu
            } else if self.policy.ends_with("-lrm") {
                AccessMode::Lrm
            } else {
                AccessMode::Lru
            },
            lfu_log_factor: self.lfu_log_factor,
            lfu_decay_minutes: self.lfu_decay_minutes,
        }
    }
    fn budget(&self) -> Duration {
        Duration::from_micros(if self.tenacity <= 10 {
            50 * u64::from(self.tenacity)
        } else if self.tenacity < 100 {
            (500.0 * 1.15_f64.powi(self.tenacity as i32 - 10)) as u64
        } else {
            u64::MAX
        })
    }
}
pub(crate) struct Manager {
    options: Mutex<Options>,
    limit_changes: Mutex<()>,
    initialized: OnceLock<()>,
    limit: AtomicUsize,
    modes: OnceLock<crate::modes::Modes>,
    cursor: Mutex<u64>,
    random: AtomicU64,
    evicted: AtomicU64,
}
impl Default for Manager {
    fn default() -> Self {
        let options = INITIAL.get().cloned().unwrap_or_default();
        Self {
            limit: AtomicUsize::new(options.limit),
            options: Mutex::new(options),
            limit_changes: Mutex::new(()),
            initialized: OnceLock::new(),
            modes: OnceLock::new(),
            cursor: Mutex::new(0),
            random: AtomicU64::new(0x9e3779b97f4a7c15),
            evicted: AtomicU64::new(0),
        }
    }
}
/// Only the physical counter needs all shards. Its lifetime encloses CONFIG
/// (or its entire EXEC), so the new quota is usable by the very next child.
pub(crate) struct LimitChange<'a> {
    _owner: std::sync::MutexGuard<'a, ()>,
    manager: &'a Manager,
    view: Option<&'a dyn nazo_state::MemoryIntrospection>,
}
impl Drop for LimitChange<'_> {
    fn drop(&mut self) {
        // Include failed validation and WATCH aborts in the same handoff.
        if !self.manager.enabled()
            && let Some(view) = self.view
        {
            view.track_memory_limit(false);
        }
    }
}

impl Manager {
    pub(crate) fn bind_modes(&self, modes: &crate::modes::Modes) {
        let _ = self.modes.set(modes.clone());
    }
    pub(crate) fn options(&self) -> Options {
        self.options.lock().unwrap().clone()
    }
    pub(crate) fn prepare_limit<'a>(&'a self, db: &'a impl Engine) -> LimitChange<'a> {
        let change = LimitChange {
            _owner: self.limit_changes.lock().unwrap(),
            manager: self,
            view: db.memory_view(),
        };
        if let Some(view) = change.view {
            view.track_memory_limit(true);
        }
        change
    }
    fn index_limit(db: &impl Engine, limit: usize) {
        #[cfg(not(feature = "search"))]
        let _ = (db, limit);
        #[cfg(feature = "search")]
        if let Some(cache) = db.search_cache() {
            cache.set_memory_limit(limit);
        }
    }
    pub(crate) fn initialize(&self, db: &impl Engine) -> io::Result<()> {
        if self.initialized.get().is_none() {
            // First publication and CONFIG share the options owner. A delayed
            // initializer must not overwrite a configuration that already won.
            let options = self.options.lock().unwrap();
            if self.initialized.get().is_none() {
                db.configure_access(options.access())?;
                if let Some(view) = db.memory_view() {
                    view.track_memory_limit(options.limit != 0);
                }
                Self::index_limit(db, options.limit);
                let _ = self.initialized.set(());
                if let Some(modes) = self.modes.get() {
                    modes.clear(crate::modes::MEM_UNINIT, Ordering::Release);
                }
            }
        }
        Ok(())
    }
    pub(crate) fn configure(&self, next: Options, db: &impl Engine) -> io::Result<()> {
        let mut options = self.options.lock().unwrap();
        db.configure_access(next.access())?;
        let limit = next.limit;
        Self::index_limit(db, limit);
        *options = next;
        if let Some(modes) = self.modes.get() {
            modes.set_to(crate::modes::MEMORY_LIMIT, limit != 0, Ordering::Release);
        }
        self.limit.store(limit, Ordering::Release);
        Ok(())
    }
    pub(crate) fn enabled(&self) -> bool {
        self.limit.load(Ordering::Relaxed) != 0
    }
    fn allocated(db: &impl Engine) -> io::Result<usize> {
        match db.memory_view() {
            Some(store) => store.memory_allocated(),
            None => Ok(db.memory_usage()?.allocated_bytes),
        }
    }
    pub(crate) fn preflight(&self, db: &impl Engine, waiters: &Waiters) -> io::Result<Pressure> {
        let limit = self.limit.load(Ordering::Acquire);
        if limit == 0 || crate::replay::replaying() {
            return Ok(Pressure::default());
        }
        #[cfg(feature = "replication")]
        if (waiters.modes.raw() & crate::modes::FOLLOWER) != 0
            && waiters.follower.active()
            && self.options.lock().unwrap().replica_ignore
        {
            return Ok(Pressure::enter(false));
        }
        if Self::allocated(db)? <= limit {
            return Ok(Pressure::enter(false));
        }
        self.preflight_evict(db, waiters)
    }
    #[cold]
    fn preflight_evict(&self, db: &impl Engine, waiters: &Waiters) -> io::Result<Pressure> {
        // Eviction precedes the user command's replication scope. In particular
        // evicting an INCR predecessor must publish DEL before replaying INCR.
        #[cfg(feature = "replication")]
        let mut history = waiters.primary.lock_if_active();
        #[cfg(feature = "replication")]
        if let Some(history) = history.as_mut() {
            waiters.primary.preflight(history, db);
        }
        let allowed = self.admit(db, waiters, true);
        #[cfg(feature = "replication")]
        if let Some(history) = history.as_mut() {
            waiters.primary.capture(history, db);
        }
        Ok(Pressure::enter(!allowed?))
    }
    pub(crate) fn admit(
        &self,
        db: &impl Engine,
        waiters: &Waiters,
        deny: bool,
    ) -> io::Result<bool> {
        if !self.enabled() || crate::replay::replaying() {
            return Ok(true);
        }
        let options = self.options();
        #[cfg(feature = "replication")]
        if options.replica_ignore && waiters.follower.active() {
            return Ok(true);
        }
        if Self::allocated(db)? <= options.limit {
            return Ok(true);
        }
        if waiters.clients.memory_paused() {
            return Ok(true);
        }
        if options.policy == "noeviction" {
            return Ok(!deny);
        }
        // One pressure owner avoids over-eviction by concurrent client workers.
        let mut cursor = self.cursor.lock().unwrap();
        let start = Instant::now();
        let volatile = options.policy.starts_with("volatile-");
        let mut blessed = false;
        let mut rounds = 0;
        let mut removed = 0;
        loop {
            if Self::allocated(db)? <= options.limit {
                return Ok(true);
            }
            let (next, mut candidates) =
                db.eviction_candidates(*cursor, options.samples.saturating_mul(8))?;
            *cursor = next;
            candidates.retain(|candidate| {
                if nazo_state::DatabaseId::split(&candidate.key).is_none() {
                    return false;
                }
                if volatile && candidate.metadata.expires_at.is_none() {
                    return false;
                }
                if candidate.metadata.no_evict {
                    blessed = true;
                    return false;
                }
                true
            });
            if !candidates.is_empty() {
                let index = if options.policy.ends_with("-random") {
                    let mut seed = self.random.load(Ordering::Relaxed);
                    seed ^= seed << 13;
                    seed ^= seed >> 7;
                    seed ^= seed << 17;
                    self.random.store(seed, Ordering::Relaxed);
                    seed as usize % candidates.len()
                } else if options.policy.ends_with("-lfu") {
                    candidates
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, c)| c.metadata.frequency)
                        .unwrap()
                        .0
                } else if options.policy.ends_with("-ttl") {
                    candidates
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, c)| c.metadata.expires_at)
                        .unwrap()
                        .0
                } else {
                    candidates
                        .iter()
                        .enumerate()
                        .max_by_key(|(_, c)| c.metadata.idle_seconds)
                        .unwrap()
                        .0
                };
                let candidate = &candidates[index];
                #[cfg(feature = "replication")]
                let (id, key) = crate::database::unpack(&candidate.key)?;
                #[cfg(feature = "replication")]
                let database = crate::database::Database::new(db, id).with_waiters(waiters);
                #[cfg(feature = "replication")]
                let mut command = Vec::with_capacity(3 + key.len());
                #[cfg(feature = "replication")]
                command.extend_from_slice(b"DEL");
                #[cfg(feature = "replication")]
                command.extend_from_slice(key);
                #[cfg(feature = "replication")]
                let spans = [(0, 3), (3, command.len())];
                #[cfg(feature = "replication")]
                let args = Args::from_spans(&command, &spans);
                #[cfg(feature = "replication")]
                let effect = crate::replication::effects::Command::begin(&database, id, args);
                let changed = db.evict_if_eligible(&candidate.key, volatile)?;
                #[cfg(feature = "replication")]
                effect.finish(
                    &database,
                    id,
                    args,
                    if changed { b":1\r\n" } else { b":0\r\n" },
                );
                if changed {
                    removed += 1;
                    self.evicted.fetch_add(1, Ordering::Relaxed);
                }
            }
            rounds += 1;
            if start.elapsed() >= options.budget() && removed > 0 {
                return Ok(true);
            }
            if next == 0 || rounds >= 8 {
                let used = Self::allocated(db)?;
                let allowed = used <= options.limit
                    || (blessed && used.saturating_sub(options.limit) <= options.limit / 4);
                if allowed || !deny {
                    return Ok(true);
                }
                if removed == 0 {
                    return Ok(false);
                }
                // Enough candidates existed to keep an incremental cycle alive.
                // Future commands / the bounded maintenance cycle continue it.
                return Ok(true);
            }
        }
    }
    pub(crate) fn reset_stats(&self) {
        self.evicted.store(0, Ordering::Relaxed);
    }
    pub(crate) fn info(&self, db: &impl Engine) -> io::Result<String> {
        let m = db.memory_usage()?;
        let o = self.options();
        let overhead = m.allocated_bytes.saturating_sub(m.payload_bytes);
        Ok(format!(
            "# Memory\r\nused_memory:{}\r\nused_memory_human:{}B\r\nused_memory_peak:{}\r\nused_memory_overhead:{overhead}\r\nused_memory_dataset:{}\r\nmaxmemory:{}\r\nmaxmemory_policy:{}\r\nmem_allocator:rust-global\r\nnazo_tracked_store_bytes:{}\r\n",
            m.allocated_bytes,
            m.allocated_bytes,
            m.peak_bytes,
            m.payload_bytes,
            o.limit,
            o.policy,
            m.allocated_bytes
        ))
    }
    pub(crate) fn stats(&self) -> String {
        format!("evicted_keys:{}\r\n", self.evicted.load(Ordering::Relaxed))
    }
}
pub(crate) fn command(
    db: &impl Engine,
    a: Args<'_>,
    version: RespVersion,
    out: &mut Vec<u8>,
) -> io::Result<bool> {
    let object = a.at(0).eq_ignore_ascii_case(b"OBJECT");
    let memory = a.at(0).eq_ignore_ascii_case(b"MEMORY");
    if !object && !memory {
        return Ok(false);
    }
    if !crate::diagnostics::admit(a, out) {
        return Ok(true);
    }
    let sub = a.at(1);
    if sub.eq_ignore_ascii_case(b"HELP") {
        crate::diagnostics::help(if object { "object" } else { "memory" }, out);
        return Ok(true);
    }
    if object {
        let _peek = nazo_state::AccessNoTouch::enter();
        let Some(meta) = db.key_memory(a.at(2))? else {
            out.extend_from_slice(resp::nil(version));
            return Ok(true);
        };
        if sub.eq_ignore_ascii_case(b"ENCODING") {
            resp::bulk(out, Some(meta.encoding.as_bytes()));
        } else if sub.eq_ignore_ascii_case(b"REFCOUNT") {
            resp::int(out, 1);
        } else if sub.eq_ignore_ascii_case(b"IDLETIME") {
            if db.access_config().mode == AccessMode::Lfu {
                resp::error(
                    out,
                    "-ERR An LFU maxmemory policy is selected, idle time not tracked. Please note that when switching between policies at runtime LRU and LFU data will take some time to adjust.",
                );
            } else {
                number(out, meta.idle_seconds);
            }
        } else if sub.eq_ignore_ascii_case(b"FREQ") {
            if db.access_config().mode != AccessMode::Lfu {
                resp::error(
                    out,
                    "-ERR An LFU maxmemory policy is not selected, access frequency not tracked. Please note that when switching between policies at runtime LRU and LFU data will take some time to adjust.",
                );
            } else {
                number(out, u64::from(meta.frequency));
            }
        }
        return Ok(true);
    }
    if sub.eq_ignore_ascii_case(b"USAGE") {
        let mut i = 3;
        while i < a.len() {
            if !a.at(i).eq_ignore_ascii_case(b"SAMPLES") || i + 1 == a.len() {
                resp::error(out, "-ERR syntax error");
                return Ok(true);
            }
            let Some(count) = std::str::from_utf8(a.at(i + 1))
                .ok()
                .and_then(|v| v.parse::<i64>().ok())
            else {
                resp::error(out, "-ERR value is not an integer or out of range");
                return Ok(true);
            };
            if count < 0 {
                resp::error(out, "-ERR syntax error");
                return Ok(true);
            }
            i += 2;
        }
        let _peek = nazo_state::AccessNoTouch::enter();
        if let Some(meta) = db.key_memory(a.at(2))? {
            number(out, meta.allocated_bytes as u64);
        } else {
            out.extend_from_slice(resp::nil(version));
        }
    } else if sub.eq_ignore_ascii_case(b"PURGE") {
        db.reclaim_memory()?;
        out.extend_from_slice(resp::OK);
    } else if sub.eq_ignore_ascii_case(b"MALLOC-STATS") {
        resp::bulk(out, Some(b"Stats not supported for the current allocator"));
    } else if sub.eq_ignore_ascii_case(b"DOCTOR") {
        let mut m = db.memory_usage()?;
        m.keys = db.logical_key_count()?;
        let text = format!(
            "The state engine holds {} allocated bytes for {} keys, including {} payload bytes. MEMORY STATS reports store-owned capacity; allocator arena statistics are unavailable with the host allocator.\n",
            m.allocated_bytes, m.keys, m.payload_bytes
        );
        crate::client::text_reply(out, text.as_bytes(), version);
    } else if sub.eq_ignore_ascii_case(b"STATS") {
        let mut usage = db.memory_usage()?;
        usage.keys = db.logical_key_count()?;
        memory_stats(usage, version, out);
    }
    Ok(true)
}
fn memory_stats(m: MemoryUsage, v: RespVersion, out: &mut Vec<u8>) {
    // The exact store-owned allocator capacities are exposed. Rust's host
    // allocator does not provide jemalloc arena/fragmentation statistics.
    let fields = [
        ("peak.allocated", m.peak_bytes),
        ("total.allocated", m.allocated_bytes),
        (
            "overhead.total",
            m.allocated_bytes.saturating_sub(m.payload_bytes),
        ),
        ("keys.count", m.keys),
        (
            "keys.bytes-per-key",
            m.allocated_bytes.checked_div(m.keys).unwrap_or(0),
        ),
        ("dataset.bytes", m.payload_bytes),
    ];
    resp::map_header(out, fields.len() + 2, v);
    for (name, value) in fields {
        label(out, name);
        number(out, value as u64);
    }
    label(out, "dataset.percentage");
    real(
        out,
        v,
        if m.allocated_bytes == 0 {
            0.0
        } else {
            100.0 * m.payload_bytes as f64 / m.allocated_bytes as f64
        },
    );
    label(out, "peak.percentage");
    real(
        out,
        v,
        if m.peak_bytes == 0 {
            0.0
        } else {
            100.0 * m.allocated_bytes as f64 / m.peak_bytes as f64
        },
    );
}
pub(crate) fn deny_oom(a: Args<'_>) -> bool {
    crate::commands::acl_metadata(a).is_some_and(|(_, row)| row.deny_oom)
}
fn number(out: &mut Vec<u8>, v: u64) {
    resp::int(out, v.min(i64::MAX as u64) as i64);
}
fn label(out: &mut Vec<u8>, name: &str) {
    resp::bulk(out, Some(name.as_bytes()));
}
fn real(out: &mut Vec<u8>, v: RespVersion, n: f64) {
    let raw = n.to_string();
    if v == RespVersion::Resp3 {
        out.push(b',');
        out.extend_from_slice(raw.as_bytes());
        out.extend_from_slice(b"\r\n");
    } else {
        resp::bulk(out, Some(raw.as_bytes()));
    }
}
