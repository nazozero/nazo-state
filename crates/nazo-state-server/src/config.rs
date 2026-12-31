//! Runtime settings whose effects are implemented by the command engine.
pub(crate) mod file;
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

            timeout: 0,
            array: ArrayConfig::default(),
            stream: StreamConfig::default(),
            bitmap_roaring: false,
        }
    }
}
impl Initial {
    // Parse one field on the candidate. The caller validates related fields
    // and publishes the whole configuration only after all options succeed.
    pub(crate) fn set(&mut self, name: &[u8], value: &[u8]) -> Option<Result<(), String>> {
        let buffer_limit = || {
            integer(value, 1024 * 1024, i64::MAX as u64, true).and_then(|n| {
                usize::try_from(n).map_err(|_| "argument exceeds address space".to_owned())
            })
        };
        Some(match name {
            b"maxclients" => {
                integer(value, 1, u32::MAX as u64, false).map(|n| self.max_clients = n as usize)
            }
            b"proto-max-bulk-len" => buffer_limit().map(|n| self.bulk_limit = n),
            b"client-query-buffer-limit" => buffer_limit().map(|n| self.query_limit = n),
            b"timeout" => integer(value, 0, i32::MAX as u64, false).map(|n| self.timeout = n),
            b"bitmap-default-roaring" => {
                if value.eq_ignore_ascii_case(b"yes") || value.eq_ignore_ascii_case(b"no") {
                    self.bitmap_roaring = value.eq_ignore_ascii_case(b"yes");
                    Ok(())
                } else {
                    Err("argument must be 'yes' or 'no'".to_owned())
                }
            }
            b"array-slice-size" => {
                integer(value, 256, 65536, false).map(|n| self.array.slice_size = n as u32)
            }
            b"array-sparse-kmax" => {
                integer(value, 0, 256, false).map(|n| self.array.sparse_max = n as u32)
            }
            b"array-sparse-kmin" => {
                integer(value, 0, 256, false).map(|n| self.array.sparse_min = n as u32)
            }
            b"stream-node-max-bytes" => {
                integer(value, 0, i64::MAX as u64, true).map(|n| self.stream.node_max_bytes = n)
            }
            b"stream-node-max-entries" => {
                integer(value, 0, i64::MAX as u64, false).map(|n| self.stream.node_max_entries = n)
            }
            b"stream-idmp-duration" => {
                let range = StreamConfig::IDMP_DURATION;
                integer(value, *range.start(), *range.end(), false)
                    .map(|n| self.stream.idmp_duration = n)
            }
            b"stream-idmp-maxsize" => {
                let range = StreamConfig::IDMP_MAX_SIZE;
                integer(value, *range.start() as u64, *range.end() as u64, false)
                    .map(|n| self.stream.idmp_max_size = n as usize)
            }
            _ => return None,
        })
    }
}

pub(crate) fn option_values(name: &[u8]) -> usize {
    match name {
        b"sentinel" => 0,
        b"replicaof" => 2,
        _ => 1,
    }
}

pub(crate) static INITIAL: OnceLock<Initial> = OnceLock::new();
pub(crate) struct Config {
    values: Mutex<Values>,
    revision: AtomicU64,
    max_clients: AtomicUsize,
    bulk_limit: AtomicUsize,
    query_limit: AtomicUsize,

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

            timeout: AtomicU64::new(0),
        }
    }
}
pub(crate) fn sets_memory_limit(args: Args<'_>) -> bool {
    args.at(0).eq_ignore_ascii_case(b"CONFIG")
        && args
            .get(1)
            .is_some_and(|sub| sub.eq_ignore_ascii_case(b"SET"))
        && args
            .tail(2)
            .step_by(2)
            .any(|name| name.eq_ignore_ascii_case(b"maxmemory"))
}

impl Config {
    #[cfg(all(feature = "cluster", feature = "timeseries"))]
    pub(crate) fn password(&self) -> Vec<u8> {
        self.values.lock().unwrap().password.clone()
    }
    pub(crate) fn initialize(&self, db: &impl Engine, waiters: &Waiters) -> io::Result<()> {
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
        file::initialize(db, waiters)
    }
    fn install(&self, initial: &Initial) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.max_clients
            .store(initial.max_clients, Ordering::Relaxed);
        self.bulk_limit.store(initial.bulk_limit, Ordering::Relaxed);
        self.query_limit
            .store(initial.query_limit, Ordering::Relaxed);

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

            timeout: self.timeout(),
            array: db.array_config(),
            stream: db.stream_config(),
            bitmap_roaring: db.bitmap_default_roaring(),
        }
    }
    fn rows(
        &self,
        db: &impl Engine,
        waiters: &Waiters,
        values: &Values,
    ) -> Vec<(&'static [u8], Vec<u8>)> {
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
        rows
    }
    pub(crate) fn command(
        &self,
        db: &impl Engine,
        waiters: &Waiters,
        args: Args<'_>,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        let _limit = sets_memory_limit(args).then(|| waiters.memory.prepare_limit(db));
        self.apply(db, waiters, args, version, out)
    }
    /// EXEC prepares limit tracking before acquiring its row guards.
    pub(crate) fn apply(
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
            let mut rows = self.rows(db, waiters, &values);
            drop(values);
            crate::commands::scan::filter_config(&mut rows, args.tail(2));
            resp::map_header(out, rows.len(), version);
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
                if !seen.insert(canonical(&lower).to_vec()) {
                    failed(out, name, "duplicate parameter");
                    return Ok(true);
                }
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
                    b"tracking-table-max-keys" => integer(value, 0, isize::MAX as u64, false)
                        .map(|n| tracking = Some(n as usize)),
                    _ if let Some(result) = next.set(&lower, value) => {
                        if lower.starts_with(b"array-") {
                            last_array = Some(name);
                        } else if lower.starts_with(b"stream-") {
                            stream_changed = true;
                        }
                        result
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
                    _ if let Some(result) = search.modern_set(&lower, value) => {
                        search_changes.push((name, value));
                        if matches!(
                            lower.as_slice(),
                            b"search-min-stem-len" | b"search-min-phonetic-term-len"
                        ) {
                            indexing_name = Some(name);
                        }
                        result
                    }
                    _ if let Some(result) = diagnostics.set(&lower, value) => {
                        diagnostics_changed = true;
                        result
                    }
                    _ if let Some(result) = memory.set(&lower, value) => {
                        memory_changed = true;
                        result
                    }
                    _ if let Some(result) = persistence.set(&lower, value, true) => {
                        persistence_changed = true;
                        result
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
            // EXEC presents a staged engine. Its backing storage mode is
            // fixed at startup and shared by every command in the batch.
            #[cfg(feature = "disk")]
            if memory_changed
                && persistence.disk
                && let Err(error) = memory.validate_disk()
            {
                failed(out, b"maxmemory", &error.to_string());
                return Ok(true);
            }
            if persistence_changed {
                #[cfg(feature = "disk")]
                if persistence.disk
                    && let Err(reason) = persistence.validate_disk_filename()
                {
                    failed(out, b"dbfilename", reason);
                    return Ok(true);
                }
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
                file::rewrite(db, waiters, out);
            }
        } else {
            return Ok(false);
        }
        Ok(true)
    }
}
fn canonical(name: &[u8]) -> &[u8] {
    match name {
        b"slave-ignore-maxmemory" => b"replica-ignore-maxmemory",
        b"slave-serve-stale-data" => b"replica-serve-stale-data",
        _ => name,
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
