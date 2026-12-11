//! Runtime settings whose effects are implemented by the command engine.
use crate::{
    engine::Engine,
    resp::{self, Args},
    resp_codec::RespVersion,
    session::Waiters,
};
use nazo_state::native::{ArrayConfig, StreamConfig};
use std::{
    collections::BTreeSet,
    io,
    sync::{
        Mutex, OnceLock,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
};

#[derive(Clone)]
pub(crate) struct Initial {
    pub max_clients: usize,
    pub bulk_limit: usize,
    pub query_limit: usize,
    #[cfg(feature = "lua")]
    pub lua_time_limit: u64,
    pub timeout: u64,
    pub array: ArrayConfig,
    pub stream: StreamConfig,
    pub bitmap_roaring: bool,
}
impl Default for Initial {
    fn default() -> Self {
        Self {
            max_clients: 10_000,
            bulk_limit: 512 * 1024 * 1024,
            query_limit: 1024 * 1024 * 1024,
            #[cfg(feature = "lua")]
            lua_time_limit: 5000,
            timeout: 0,
            array: ArrayConfig::default(),
            stream: StreamConfig::default(),
            bitmap_roaring: false,
        }
    }
}
pub(crate) static INITIAL: OnceLock<Initial> = OnceLock::new();
pub(crate) struct Config {
    values: Mutex<Values>,
    revision: AtomicU64,
    max_clients: AtomicUsize,
    bulk_limit: AtomicUsize,
    query_limit: AtomicUsize,
    #[cfg(feature = "lua")]
    pub lua_time_limit: AtomicU64,
    timeout: AtomicU64,
}
#[derive(Default)]
struct Values {
    password: Vec<u8>,
}
impl Default for Config {
    fn default() -> Self {
        let initial = Initial::default();
        Self {
            values: Mutex::default(),
            revision: AtomicU64::new(0),
            max_clients: AtomicUsize::new(initial.max_clients),
            bulk_limit: AtomicUsize::new(initial.bulk_limit),
            query_limit: AtomicUsize::new(initial.query_limit),
            #[cfg(feature = "lua")]
            lua_time_limit: AtomicU64::new(initial.lua_time_limit),
            timeout: AtomicU64::new(0),
        }
    }
}
impl Config {
    #[cfg(all(feature = "cluster", feature = "timeseries"))]
    pub(crate) fn password(&self) -> Vec<u8> {
        self.values.lock().unwrap().password.clone()
    }
    pub(crate) fn initialize(&self, db: &impl Engine) -> io::Result<()> {
        if let Some(initial) = INITIAL.get() {
            db.set_array_config(initial.array)?;
            db.set_stream_config(initial.stream)?;
            db.set_bitmap_default_roaring(initial.bitmap_roaring)?;
            self.install(initial);
        }
        if let Some(password) = crate::acl::OPTIONS
            .get()
            .and_then(|options| options.password.as_ref())
        {
            self.values.lock().unwrap().password = password.clone();
        }
        Ok(())
    }
    fn install(&self, initial: &Initial) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.max_clients
            .store(initial.max_clients, Ordering::Relaxed);
        self.bulk_limit.store(initial.bulk_limit, Ordering::Relaxed);
        self.query_limit
            .store(initial.query_limit, Ordering::Relaxed);
        #[cfg(feature = "lua")]
        self.lua_time_limit
            .store(initial.lua_time_limit, Ordering::Relaxed);
        self.timeout.store(initial.timeout, Ordering::Relaxed);
        self.revision.fetch_add(1, Ordering::Release);
    }
    pub(crate) fn max_clients(&self) -> usize {
        self.max_clients.load(Ordering::Relaxed)
    }
    pub(crate) fn timeout(&self) -> u64 {
        self.timeout.load(Ordering::Relaxed)
    }
    pub(crate) fn protocol_limits(&self) -> (usize, usize) {
        loop {
            let before = self.revision.load(Ordering::Acquire);
            if before & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let pair = (
                self.bulk_limit.load(Ordering::Relaxed),
                self.query_limit.load(Ordering::Relaxed),
            );
            if before == self.revision.load(Ordering::Acquire) {
                return pair;
            }
        }
    }
    fn current(&self, db: &impl Engine) -> Initial {
        let (bulk_limit, query_limit) = self.protocol_limits();
        Initial {
            max_clients: self.max_clients(),
            bulk_limit,
            query_limit,
            #[cfg(feature = "lua")]
            lua_time_limit: self.lua_time_limit.load(Ordering::Relaxed),
            timeout: self.timeout(),
            array: db.array_config(),
            stream: db.stream_config(),
            bitmap_roaring: db.bitmap_default_roaring(),
        }
    }
    pub(crate) fn command(
        &self,
        db: &impl Engine,
        waiters: &Waiters,
        args: Args<'_>,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        if !args.at(0).eq_ignore_ascii_case(b"CONFIG") {
            return Ok(false);
        }
        if crate::commands::builtin_help(args, out) {
            return Ok(true);
        }
        let Some(sub) = args.get(1) else {
            resp::wrong_arity(out, b"CONFIG");
            return Ok(true);
        };
        if sub.eq_ignore_ascii_case(b"GET") {
            if args.len() < 3 {
                resp::wrong_arity(out, b"config|get");
                return Ok(true);
            }
            let values = self.values.lock().unwrap();
            let current = self.current(db);
            let number = |n: u64| n.to_string().into_bytes();
            let mut rows = vec![
                (
                    b"bitmap-default-roaring".as_slice(),
                    if current.bitmap_roaring {
                        b"yes".to_vec()
                    } else {
                        b"no".to_vec()
                    },
                ),
                (b"maxclients".as_slice(), number(current.max_clients as u64)),
                (b"proto-max-bulk-len", number(current.bulk_limit as u64)),
                (
                    b"client-query-buffer-limit",
                    number(current.query_limit as u64),
                ),
                #[cfg(feature = "lua")]
                (b"lua-time-limit", number(current.lua_time_limit)),
                #[cfg(feature = "lua")]
                (b"busy-reply-threshold", number(current.lua_time_limit)),
                (b"timeout", number(current.timeout)),
                (
                    b"tracking-table-max-keys",
                    number(waiters.tracking.limit() as u64),
                ),
                (b"array-slice-size", number(current.array.slice_size as u64)),
                (
                    b"array-sparse-kmax",
                    number(current.array.sparse_max as u64),
                ),
                (
                    b"array-sparse-kmin",
                    number(current.array.sparse_min as u64),
                ),
                (
                    b"stream-node-max-bytes",
                    number(current.stream.node_max_bytes),
                ),
                (
                    b"stream-node-max-entries",
                    number(current.stream.node_max_entries),
                ),
                (
                    b"stream-idmp-duration",
                    number(current.stream.idmp_duration),
                ),
                (
                    b"stream-idmp-maxsize",
                    number(current.stream.idmp_max_size as u64),
                ),
                (b"requirepass", values.password.clone()),
                (
                    b"aclfile",
                    crate::acl::OPTIONS
                        .get()
                        .and_then(|options| options.file.as_ref())
                        .map_or_else(Vec::new, |path| {
                            path.as_os_str().as_encoded_bytes().to_vec()
                        }),
                ),
                (
                    b"databases",
                    match waiters.databases {
                        crate::database::DatabaseLimit::Redis(n) => n.to_string().into_bytes(),
                        crate::database::DatabaseLimit::Sparse => b"unlimited".to_vec(),
                    },
                ),
                #[cfg(feature = "vector")]
                (
                    b"vset-force-single-threaded-execution",
                    if waiters.vector_single_threaded.load(Ordering::Relaxed) {
                        b"yes".to_vec()
                    } else {
                        b"no".to_vec()
                    },
                ),
                (
                    b"cluster-enabled",
                    if waiters.cluster_mode() {
                        b"yes".to_vec()
                    } else {
                        b"no".to_vec()
                    },
                ),
            ];
            rows.extend(waiters.persistence.config_rows());
            #[cfg(feature = "search")]
            rows.extend(waiters.search.settings.lock().unwrap().modern_rows());
            rows.extend(waiters.clients.diagnostics.options().rows());
            rows.extend(waiters.memory.options().rows());
            #[cfg(feature = "replication")]
            let serve_stale = if waiters.follower.serve_stale() {
                b"yes".as_slice()
            } else {
                b"no".as_slice()
            };
            #[cfg(feature = "replication")]
            rows.push((b"replica-serve-stale-data", serve_stale.to_vec()));
            #[cfg(feature = "replication")]
            rows.push((b"slave-serve-stale-data", serve_stale.to_vec()));
            rows.retain(|(name, _)| {
                args.tail(2)
                    .any(|pattern| crate::commands::scan::config_pattern_matches(pattern, name))
            });
            let map = version == RespVersion::Resp3;
            out.extend_from_slice(resp::numeric_line(
                &mut [0; 24],
                if map { b'%' } else { b'*' },
                (rows.len() * if map { 1 } else { 2 }) as i64,
            ));
            for (name, value) in rows {
                resp::bulk(out, Some(name));
                resp::bulk(out, Some(&value));
            }
        } else if sub.eq_ignore_ascii_case(b"SET") {
            if args.len() < 4 || !args.len().is_multiple_of(2) {
                resp::wrong_arity(out, b"config|set");
                return Ok(true);
            }
            let mut values = self.values.lock().unwrap();
            #[cfg(feature = "search")]
            let has_search = args.tail(2).step_by(2).any(|name| {
                name.get(..7)
                    .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"search-"))
            });
            #[cfg(feature = "search")]
            let mut search = if has_search {
                *waiters.search.settings.lock().unwrap()
            } else {
                Default::default()
            };
            #[cfg(feature = "search")]
            let mut search_changes = Vec::new();
            #[cfg(feature = "search")]
            let mut indexing_name = None;
            let mut next = self.current(db);
            let mut password = None;
            #[cfg(feature = "vector")]
            let mut vector = None;
            let mut tracking = None;
            let mut seen = BTreeSet::new();
            let mut last_array = None;
            let mut stream_changed = false;
            let mut persistence = waiters.persistence.options();
            let mut persistence_changed = false;
            let mut diagnostics = waiters.clients.diagnostics.options();
            let mut diagnostics_changed = false;
            let mut memory = waiters.memory.options();
            let mut memory_changed = false;
            #[cfg(feature = "replication")]
            let mut serve_stale = None;
            for index in (2..args.len()).step_by(2) {
                let (name, value) = (args.at(index), args.at(index + 1));
                let lower = name.to_ascii_lowercase();
                let canonical = if cfg!(feature = "lua") && lower == b"lua-time-limit" {
                    b"busy-reply-threshold".to_vec()
                } else if lower == b"slave-ignore-maxmemory" {
                    b"replica-ignore-maxmemory".to_vec()
                } else if lower == b"slave-serve-stale-data" {
                    b"replica-serve-stale-data".to_vec()
                } else {
                    lower.clone()
                };
                if !seen.insert(canonical) {
                    failed(out, name, "duplicate parameter");
                    return Ok(true);
                }
                #[cfg(feature = "search")]
                let search_result = search.modern_set(&lower, value);
                let result = match lower.as_slice() {
                    #[cfg(feature = "replication")]
                    b"replica-serve-stale-data" | b"slave-serve-stale-data" => {
                        if value.eq_ignore_ascii_case(b"yes") || value.eq_ignore_ascii_case(b"no") {
                            serve_stale = Some(value.eq_ignore_ascii_case(b"yes"));
                            Ok(())
                        } else {
                            Err("argument must be 'yes' or 'no'".to_owned())
                        }
                    }
                    b"maxclients" => integer(value, 1, u32::MAX as u64, false)
                        .map(|n| next.max_clients = n as usize),
                    b"proto-max-bulk-len" => integer(value, 1024 * 1024, i64::MAX as u64, true)
                        .and_then(|n| {
                            usize::try_from(n)
                                .map_err(|_| "argument exceeds address space".to_owned())
                        })
                        .map(|n| next.bulk_limit = n),
                    b"client-query-buffer-limit" => {
                        integer(value, 1024 * 1024, i64::MAX as u64, true)
                            .and_then(|n| {
                                usize::try_from(n)
                                    .map_err(|_| "argument exceeds address space".to_owned())
                            })
                            .map(|n| next.query_limit = n)
                    }
                    #[cfg(feature = "lua")]
                    b"lua-time-limit" | b"busy-reply-threshold" => {
                        integer(value, 0, i64::MAX as u64, false).map(|n| next.lua_time_limit = n)
                    }
                    b"tracking-table-max-keys" => integer(value, 0, isize::MAX as u64, false)
                        .map(|n| tracking = Some(n as usize)),
                    b"timeout" => {
                        integer(value, 0, i32::MAX as u64, false).map(|n| next.timeout = n)
                    }
                    b"bitmap-default-roaring" => {
                        if value.eq_ignore_ascii_case(b"yes") || value.eq_ignore_ascii_case(b"no") {
                            next.bitmap_roaring = value.eq_ignore_ascii_case(b"yes");
                            Ok(())
                        } else {
                            Err("argument must be 'yes' or 'no'".to_owned())
                        }
                    }
                    b"array-slice-size" => {
                        last_array = Some(name);
                        integer(value, 256, 65536, false).map(|n| next.array.slice_size = n as u32)
                    }
                    b"array-sparse-kmax" => {
                        last_array = Some(name);
                        integer(value, 0, 256, false).map(|n| next.array.sparse_max = n as u32)
                    }
                    b"array-sparse-kmin" => {
                        last_array = Some(name);
                        integer(value, 0, 256, false).map(|n| next.array.sparse_min = n as u32)
                    }
                    b"stream-node-max-bytes" => {
                        stream_changed = true;
                        integer(value, 0, i64::MAX as u64, true)
                            .map(|n| next.stream.node_max_bytes = n)
                    }
                    b"stream-node-max-entries" => {
                        stream_changed = true;
                        integer(value, 0, i64::MAX as u64, false)
                            .map(|n| next.stream.node_max_entries = n)
                    }
                    b"stream-idmp-duration" => {
                        stream_changed = true;
                        integer(value, 1, 86400, false).map(|n| next.stream.idmp_duration = n)
                    }
                    b"stream-idmp-maxsize" => {
                        stream_changed = true;
                        integer(value, 1, 10000, false)
                            .map(|n| next.stream.idmp_max_size = n as usize)
                    }
                    b"requirepass" => {
                        password = Some(value.to_vec());
                        Ok(())
                    }
                    #[cfg(feature = "vector")]
                    b"vset-force-single-threaded-execution"
                        if value.eq_ignore_ascii_case(b"yes")
                            || value.eq_ignore_ascii_case(b"no") =>
                    {
                        vector = Some(value.eq_ignore_ascii_case(b"yes"));
                        Ok(())
                    }
                    #[cfg(feature = "vector")]
                    b"vset-force-single-threaded-execution" => {
                        Err("argument must be 'yes' or 'no'".to_owned())
                    }
                    b"databases" | b"cluster-enabled" | b"enable-debug-command" | b"aclfile" => {
                        Err("can't set immutable config".to_owned())
                    }
                    #[cfg(feature = "search")]
                    _ if search_result.is_some() => {
                        search_changes.push((name, value));
                        if matches!(
                            lower.as_slice(),
                            b"search-min-stem-len" | b"search-min-phonetic-term-len"
                        ) {
                            indexing_name = Some(name);
                        }
                        search_result.unwrap()
                    }
                    _ if diagnostics.set(&lower, value).is_some() => {
                        diagnostics_changed = true;
                        diagnostics.set(&lower, value).unwrap()
                    }
                    _ if memory.set(&lower, value).is_some() => {
                        memory_changed = true;
                        memory.set(&lower, value).unwrap()
                    }
                    _ if persistence.set(&lower, value, true).is_some() => {
                        persistence_changed = true;
                        persistence.set(&lower, value, true).unwrap()
                    }
                    _ => {
                        resp::error(
                            out,
                            &format!(
                                "-ERR Unknown option or number of arguments for CONFIG SET - '{}'",
                                String::from_utf8_lossy(name)
                            ),
                        );
                        return Ok(true);
                    }
                };
                if let Err(reason) = result {
                    failed(out, name, &reason);
                    return Ok(true);
                }
            }
            if let Err(error) = next.array.validate() {
                failed(
                    out,
                    last_array.unwrap_or(b"array-slice-size"),
                    &error.to_string(),
                );
                return Ok(true);
            }
            #[cfg(feature = "search")]
            let indexing = if let Some(name) = indexing_name {
                let Some(cache) = db.search_cache() else {
                    failed(out, name, "search indexing configuration is unavailable");
                    return Ok(true);
                };
                Some(cache)
            } else {
                None
            };
            if persistence_changed {
                waiters.persistence.configure(persistence);
            }
            if diagnostics_changed {
                waiters.clients.diagnostics.configure(diagnostics);
            }
            if memory_changed {
                waiters.memory.configure(memory, db)?;
            }
            #[cfg(feature = "replication")]
            if let Some(enabled) = serve_stale {
                waiters.follower.set_serve_stale(enabled);
            }
            if last_array.is_some() {
                db.set_array_config(next.array)?;
            }
            if stream_changed {
                db.set_stream_config(next.stream)?;
            }
            #[cfg(feature = "search")]
            if !search_changes.is_empty() {
                // Do not hold Search settings across snapshot or storage calls:
                // an EXEC owner can hold those rows while changing settings.
                // Merge only this batch's validated fields into the latest
                // shared state, preserving concurrent legacy FT.CONFIG edits.
                let mut settings = waiters.search.settings.lock().unwrap();
                let mut merged = *settings;
                for (name, value) in search_changes {
                    merged
                        .modern_set(name, value)
                        .expect("validated modern search option")
                        .map_err(io::Error::other)?;
                }
                if let Some(cache) = indexing {
                    cache.set_indexing_options(nazo_state::native::search::IndexingOptions {
                        min_stem: merged.min_stem as u32,
                        // Native term extents are u32-sized; larger thresholds
                        // remain observable and select no additional term.
                        min_phonetic: merged.min_phonetic.min(u32::MAX as usize) as u32,
                    })?;
                }
                *settings = merged;
            }
            if let Some(password) = password {
                waiters.acl.set_password(&password);
                values.password = password;
            }
            #[cfg(feature = "vector")]
            if let Some(enabled) = vector {
                waiters
                    .vector_single_threaded
                    .store(enabled, Ordering::Relaxed);
            }
            if let Some(limit) = tracking {
                waiters.tracking.set_limit(limit);
            }
            if next.bitmap_roaring != db.bitmap_default_roaring() {
                db.set_bitmap_default_roaring(next.bitmap_roaring)?;
            }
            self.install(&next);
            out.extend_from_slice(resp::OK);
        } else if sub.eq_ignore_ascii_case(b"RESETSTAT") {
            if args.len() != 2 {
                resp::wrong_arity(out, b"config|resetstat");
            } else {
                waiters.clients.diagnostics.reset();
                waiters.memory.reset_stats();
                out.extend_from_slice(resp::OK);
            }
        } else if sub.eq_ignore_ascii_case(b"REWRITE") {
            if args.len() != 2 {
                resp::wrong_arity(out, b"config|rewrite");
            } else {
                resp::error(out, "-ERR The server is running without a config file");
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }
}
fn failed(out: &mut Vec<u8>, name: &[u8], reason: &str) {
    resp::error(
        out,
        &format!(
            "-ERR CONFIG SET failed (possibly related to argument '{}') - {reason}",
            String::from_utf8_lossy(name)
        ),
    );
}
pub(crate) fn integer(raw: &[u8], minimum: u64, maximum: u64, memory: bool) -> Result<u64, String> {
    let lower = raw.to_ascii_lowercase();
    let (digits, multiplier) = if memory {
        let split = lower
            .iter()
            .position(|b| b.is_ascii_alphabetic())
            .unwrap_or(lower.len());
        let multiplier = match &lower[split..] {
            b"" => 1,
            b"k" => 1000,
            b"kb" => 1024,
            b"m" => 1000 * 1000,
            b"mb" => 1024 * 1024,
            b"g" => 1000 * 1000 * 1000,
            b"gb" => 1024 * 1024 * 1024,
            _ => return Err("argument couldn't be parsed into an integer".to_owned()),
        };
        (&lower[..split], multiplier)
    } else {
        (lower.as_slice(), 1)
    };
    let parsed = std::str::from_utf8(digits)
        .ok()
        .and_then(|value| value.parse::<i128>().ok())
        .and_then(|value| value.checked_mul(multiplier));
    let Some(value) = parsed else {
        return Err("argument couldn't be parsed into an integer".to_owned());
    };
    if value < i128::from(minimum) || value > i128::from(maximum) {
        return Err(format!(
            "argument must be between {minimum} and {maximum} inclusive"
        ));
    }
    Ok(value as u64)
}
