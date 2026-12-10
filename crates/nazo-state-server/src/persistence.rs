//! Redis persistence commands over a Rust snapshot and command journal.
//!
//! The native store keeps its own durability contract. The optional Redis AOF
//! is a separate recovery stream because Lua can select AOF and replica effects
//! independently, including different histories for the same key.
#[cfg(test)]
mod backup_info_tests;
mod journal;
mod modules;
mod pending;
#[cfg(test)]
mod pending_tests;

pub(crate) use pending::Pending;

use crate::{
    engine::Engine,
    resp::{self, Args},
    resp_codec::RespVersion,
    session::Waiters,
};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{
        Arc, Condvar, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fsync {
    Always,
    EverySecond,
    No,
}
impl Fsync {
    fn name(self) -> &'static str {
        match self {
            Self::Always => "always",
            Self::EverySecond => "everysec",
            Self::No => "no",
        }
    }
}

#[derive(Clone)]
pub(crate) struct Options {
    pub(crate) directory: PathBuf,
    pub(crate) filename: String,
    pub(crate) appendonly: bool,
    pub(crate) load_truncated: bool,
    pub(crate) appendfilename: String,
    pub(crate) appenddirname: String,
    pub(crate) backupdirname: String,
    pub(crate) backup_sealed_ttl: u64,
    pub(crate) fsync: Fsync,
    pub(crate) module_command: bool,
    pub(crate) shutdown_timeout: u64,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            directory: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            filename: "dump.rdb".into(),
            appendonly: false,
            load_truncated: true,
            appendfilename: "appendonly.aof".into(),
            appenddirname: "appendonlydir".into(),
            backupdirname: "backupdir".into(),
            backup_sealed_ttl: 0,
            fsync: Fsync::EverySecond,
            module_command: false,
            shutdown_timeout: 10,
        }
    }
}
pub(crate) static INITIAL: OnceLock<Options> = OnceLock::new();

fn filename(raw: &[u8]) -> Result<String, String> {
    let value = std::str::from_utf8(raw).map_err(|_| "invalid filename".to_owned())?;
    if value.is_empty()
        || Path::new(value).components().count() != 1
        || value == "."
        || value == ".."
        || value.contains(['/', '\\', '\0'])
    {
        return Err("must be a filename, not a path".into());
    }
    Ok(value.into())
}
impl Options {
    pub(crate) fn set(
        &mut self,
        name: &[u8],
        value: &[u8],
        runtime: bool,
    ) -> Option<Result<(), String>> {
        let yes_no = || {
            if value.eq_ignore_ascii_case(b"yes") {
                Ok(true)
            } else if value.eq_ignore_ascii_case(b"no") {
                Ok(false)
            } else {
                Err("argument must be 'yes' or 'no'".to_owned())
            }
        };
        Some(match name {
            b"appendonly" => yes_no().map(|v| self.appendonly = v),
            b"aof-load-truncated" => yes_no().map(|v| self.load_truncated = v),
            b"shutdown-timeout" => crate::config::integer(value, 0, i32::MAX as u64, false)
                .map(|v| self.shutdown_timeout = v),
            b"appendfsync" => match value.to_ascii_lowercase().as_slice() {
                b"always" => {
                    self.fsync = Fsync::Always;
                    Ok(())
                }
                b"everysec" => {
                    self.fsync = Fsync::EverySecond;
                    Ok(())
                }
                b"no" => {
                    self.fsync = Fsync::No;
                    Ok(())
                }
                _ => Err("argument must be 'no', 'always' or 'everysec'".into()),
            },
            b"dir" => std::str::from_utf8(value)
                .map_err(|_| "invalid directory".to_owned())
                .and_then(|v| {
                    let path = PathBuf::from(v);
                    if !path.is_dir() {
                        Err("directory does not exist".into())
                    } else {
                        self.directory = fs::canonicalize(path).map_err(|e| e.to_string())?;
                        Ok(())
                    }
                }),
            b"dbfilename" => filename(value).map(|v| self.filename = v),
            b"backup-sealed-ttl" => std::str::from_utf8(value)
                .ok()
                .and_then(|v| v.parse::<u64>().ok())
                .filter(|v| *v <= i64::MAX as u64)
                .ok_or_else(|| "argument must be a non-negative integer".into())
                .map(|v| self.backup_sealed_ttl = v),
            b"appendfilename" | b"appenddirname" | b"backupdirname" | b"enable-module-command"
                if runtime =>
            {
                Err("can't set immutable config".into())
            }
            b"appendfilename" => filename(value).map(|v| self.appendfilename = v),
            b"appenddirname" => filename(value).map(|v| self.appenddirname = v),
            b"backupdirname" => filename(value).map(|v| self.backupdirname = v),
            b"enable-module-command" => {
                if value.eq_ignore_ascii_case(b"local") {
                    self.module_command = true;
                    Ok(())
                } else {
                    yes_no().map(|v| self.module_command = v)
                }
            }
            _ => return None,
        })
    }
}
pub(crate) fn arguments(args: &mut Vec<OsString>) -> Result<Options, String> {
    let mut options = Options::default();
    for flag in [
        "--dir",
        "--dbfilename",
        "--appendonly",
        "--aof-load-truncated",
        "--shutdown-timeout",
        "--appendfilename",
        "--appenddirname",
        "--backupdirname",
        "--backup-sealed-ttl",
        "--appendfsync",
        "--enable-module-command",
    ] {
        if let Some(index) = args.iter().position(|a| a == flag) {
            let value = args
                .get(index + 1)
                .ok_or_else(|| format!("missing value for {flag}"))?;
            options
                .set(&flag.as_bytes()[2..], value.as_encoded_bytes(), false)
                .unwrap()?;
            args.drain(index..index + 2);
        }
    }
    Ok(options)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Job {
    Save,
    Rewrite,
    Backup,
}
type Execute = dyn Fn(Job, u64, u64) -> io::Result<()> + Send + Sync;

#[derive(Default)]
struct Backup {
    phase: &'static str,
    error: String,
    started: u64,
    ended: u64,
    generation: u64,
    base: Option<PathBuf>,
    incr: Option<PathBuf>,
    manifest: Option<PathBuf>,
    writer: Option<File>,
    writer_path: Option<PathBuf>,
    temporary: Option<PathBuf>,
}
impl Backup {
    fn active(&self) -> bool {
        matches!(self.phase, "pending" | "snapshotting" | "incrementing")
    }
    fn phase(&self) -> &'static str {
        if self.phase.is_empty() {
            "idle"
        } else {
            self.phase
        }
    }
}
struct State {
    job: Option<Job>,
    job_started: bool,
    background_epoch: u64,
    scheduled_save: bool,
    scheduled_rewrite: bool,
    backup: Backup,
    aof: Option<journal::Journal>,
    rewrite: Option<journal::Journal>,
    aof_generation: u64,
    last_save: u64,
    last_save_ok: bool,
    last_rewrite_ok: bool,
    error: Option<String>,
    upstream_offset: i64,
}
impl Default for State {
    fn default() -> Self {
        Self {
            job: None,
            job_started: false,
            background_epoch: 0,
            scheduled_save: false,
            scheduled_rewrite: false,
            backup: Backup::default(),
            aof: None,
            rewrite: None,
            aof_generation: 0,
            last_save: now(),
            last_save_ok: true,
            last_rewrite_ok: true,
            error: None,
            upstream_offset: 0,
        }
    }
}
pub(crate) struct Persistence {
    options: Mutex<Options>,
    state: Mutex<State>,
    execute: OnceLock<Arc<Execute>>,
    sequence: AtomicU64,
    durable: AtomicU64,
    durable_offset: AtomicI64,
    upstream_durable: AtomicI64,
    recording: AtomicBool,
    failed: AtomicBool,
    sync_worker: AtomicBool,
    background: Mutex<usize>,
    background_done: Condvar,
}
impl Default for Persistence {
    fn default() -> Self {
        Self {
            options: Mutex::new(INITIAL.get().cloned().unwrap_or_default()),
            state: Mutex::default(),
            execute: OnceLock::new(),
            sequence: AtomicU64::new(0),
            durable: AtomicU64::new(0),
            durable_offset: AtomicI64::new(-1),
            upstream_durable: AtomicI64::new(-1),
            recording: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            sync_worker: AtomicBool::new(false),
            background: Mutex::new(0),
            background_done: Condvar::new(),
        }
    }
}

pub(crate) fn unlocked(a: Args<'_>) -> bool {
    [
        b"SAVE".as_slice(),
        b"SHUTDOWN",
        b"BGSAVE",
        b"BGREWRITEAOF",
        b"BACKUP",
        b"LASTSAVE",
        b"MODULE",
        b"CONFIG",
    ]
    .iter()
    .any(|v| a.at(0).eq_ignore_ascii_case(v))
}
pub(crate) fn is_command(name: &[u8]) -> bool {
    [
        b"SAVE".as_slice(),
        b"BGSAVE",
        b"BGREWRITEAOF",
        b"LASTSAVE",
        b"BACKUP",
        b"MODULE",
    ]
    .iter()
    .any(|v| name.eq_ignore_ascii_case(v))
}
pub(crate) fn valid_arity(a: Args<'_>, out: &mut Vec<u8>) -> bool {
    if let Some((name, row)) = crate::commands::acl_metadata(a) {
        let arity = row[1].as_i64().unwrap();
        if a.len() < arity.unsigned_abs() as usize || arity > 0 && a.len() != arity as usize {
            resp::wrong_arity(out, name.as_bytes());
            return false;
        }
    }
    true
}
pub(crate) fn config_changes_appendonly(a: Args<'_>) -> bool {
    a.len() >= 3
        && a.at(0).eq_ignore_ascii_case(b"CONFIG")
        && a.at(1).eq_ignore_ascii_case(b"SET")
        && (2..a.len())
            .step_by(2)
            .any(|i| a.at(i).eq_ignore_ascii_case(b"appendonly"))
}

pub(crate) fn deferred(a: Args<'_>) -> bool {
    is_command(a.at(0))
}
// Policy changes take effect for following EXEC children, but an intermediate
// `always` must not sync if a later child restores `no`. Only CONFIG/EXEC use
// this cold boundary; ordinary reads and writes need no additional check.
thread_local! { static CONFIG_FLUSH: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) }; }
pub(crate) struct ConfigBatch(Option<bool>);
impl ConfigBatch {
    pub(crate) fn enter() -> Self {
        Self(CONFIG_FLUSH.replace(Some(false)))
    }
    pub(crate) fn finish(self, persistence: &Persistence) -> io::Result<()> {
        if CONFIG_FLUSH.get() == Some(true) {
            let options = persistence.options();
            if options.appendonly && options.fsync == Fsync::Always {
                persistence.fsync()?;
            }
        }
        Ok(())
    }
}
impl Drop for ConfigBatch {
    fn drop(&mut self) {
        CONFIG_FLUSH.set(self.0);
    }
}

type DeferredJobs = Vec<(Arc<Persistence>, Job, u64)>;
thread_local! { static DEFERRED: std::cell::RefCell<Option<DeferredJobs>> = const { std::cell::RefCell::new(None) }; }
pub(crate) struct Batch(Option<DeferredJobs>);
impl Batch {
    pub(crate) fn enter() -> Self {
        Self(DEFERRED.replace(Some(Vec::new())))
    }
}
impl Drop for Batch {
    fn drop(&mut self) {
        if let Some(jobs) = DEFERRED.replace(self.0.take()) {
            for (owner, job, generation) in jobs {
                if let Err(error) = owner.spawn_at(job, generation) {
                    eprintln!("persistence schedule: {error}");
                }
            }
        }
    }
}
impl Persistence {
    pub(crate) fn recording(&self) -> bool {
        self.recording.load(Ordering::Acquire)
    }
    fn note_recording(&self, state: &State) {
        self.recording.store(
            state.aof.is_some() || state.rewrite.is_some() || state.backup.writer.is_some(),
            Ordering::Release,
        );
    }
    fn next_job(state: &mut State) -> Option<Job> {
        if state.job.is_some() {
            return None;
        }
        let job = if state.backup.phase == "pending" {
            Job::Backup
        } else if !state.backup.active() && std::mem::take(&mut state.scheduled_rewrite) {
            Job::Rewrite
        } else if std::mem::take(&mut state.scheduled_save) {
            Job::Save
        } else {
            return None;
        };
        state.job = Some(job);
        state.job_started = false;
        Some(job)
    }
    fn start_pending(self: &Arc<Self>) -> io::Result<()> {
        let next = Self::next_job(&mut self.state.lock().unwrap());
        if let Some(job) = next {
            self.spawn(job)?;
        }
        Ok(())
    }
    fn clear_backup_files(state: &mut State) {
        state.backup.writer = None;
        let paths = [
            state.backup.base.take(),
            state.backup.incr.take(),
            state.backup.manifest.take(),
            state.backup.writer_path.take(),
            state.backup.temporary.take(),
        ]
        .into_iter()
        .flatten()
        .collect();
        journal::cleanup(paths);
        state.backup.ended = 0;
    }
    pub(crate) fn options(&self) -> Options {
        pending::options(self).unwrap_or_else(|| self.options.lock().unwrap().clone())
    }
    pub(crate) fn enabled(&self) -> bool {
        pending::enabled(self).unwrap_or_else(|| self.options.lock().unwrap().appendonly)
    }
    pub(crate) fn sequence(&self) -> u64 {
        self.sequence.load(Ordering::Acquire)
    }
    pub(crate) fn acknowledged(&self, sequence: u64) -> bool {
        self.enabled()
            && !pending::snapshot_needed(self)
            && self.durable.load(Ordering::Acquire) >= sequence
    }
    pub(crate) fn upstream_durable(&self) -> i64 {
        self.upstream_durable.load(Ordering::Acquire)
    }
    pub(crate) fn upstream(&self, offset: i64) {
        let mut state = self.state.lock().unwrap();
        state.upstream_offset = offset;
        if state.aof.is_some() && self.durable.load(Ordering::Acquire) >= self.sequence() {
            self.upstream_durable.store(offset, Ordering::Release);
        }
    }
    pub(crate) fn install_snapshot(&self, bytes: &[u8], offset: i64) -> io::Result<()> {
        let options = self.options();
        if !options.appendonly {
            return Ok(());
        }
        let mut journal = journal::Journal::create(&options)?;
        let obsolete = journal
            .install(bytes)
            .inspect_err(|error| self.poison(error))?;
        let mut state = self.state.lock().unwrap();
        state.aof = Some(journal);
        state.aof_generation = state.aof_generation.wrapping_add(1);
        self.note_recording(&state);
        state.upstream_offset = offset;
        self.durable.store(self.sequence(), Ordering::Release);
        self.upstream_durable.store(offset, Ordering::Release);
        drop(state);
        journal::cleanup(obsolete);
        Ok(())
    }
    pub(crate) fn health(&self) -> io::Result<()> {
        if !self.failed.load(Ordering::Acquire) {
            return Ok(());
        }
        self.state
            .lock()
            .unwrap()
            .error
            .as_ref()
            .map_or(Ok(()), |e| Err(io::Error::other(e.clone())))
    }
    pub(crate) fn poison(&self, error: &io::Error) {
        if self.recording() {
            self.state
                .lock()
                .unwrap()
                .error
                .get_or_insert_with(|| error.to_string());
            self.failed.store(true, Ordering::Release);
        }
    }

    pub(crate) fn config_rows(&self) -> Vec<(&'static [u8], Vec<u8>)> {
        let o = self.options();
        vec![
            (b"dir", o.directory.to_string_lossy().as_bytes().to_vec()),
            (
                b"shutdown-timeout",
                o.shutdown_timeout.to_string().into_bytes(),
            ),
            (b"dbfilename", o.filename.into_bytes()),
            (
                b"appendonly",
                if o.appendonly {
                    b"yes".to_vec()
                } else {
                    b"no".to_vec()
                },
            ),
            (b"appendfilename", o.appendfilename.into_bytes()),
            (
                b"aof-load-truncated",
                if o.load_truncated {
                    b"yes".to_vec()
                } else {
                    b"no".to_vec()
                },
            ),
            (b"appenddirname", o.appenddirname.into_bytes()),
            (b"backupdirname", o.backupdirname.into_bytes()),
            (
                b"backup-sealed-ttl",
                o.backup_sealed_ttl.to_string().into_bytes(),
            ),
            (b"appendfsync", o.fsync.name().as_bytes().to_vec()),
            (
                b"enable-module-command",
                if o.module_command {
                    b"yes".to_vec()
                } else {
                    b"no".to_vec()
                },
            ),
        ]
    }

    pub(crate) fn configure(
        self: &Arc<Self>,
        next: Options,
        db: &impl Engine,
        shared: &Waiters,
    ) -> io::Result<()> {
        if pending::configure(self, &next) {
            return Ok(());
        }
        let old = self.options();
        if next.appendonly == old.appendonly {
            // Options alone neither need a snapshot nor may re-enter the store
            // while an EXEC owns its shard guards.
            return self.configure_options(next, old.fsync);
        }
        if next.appendonly && !old.appendonly {
            shared.primary.enable(db)?;
        }
        let mut history = if crate::replication::primary::history_held() {
            None
        } else {
            shared.primary.lock_if_active()
        };
        if let Some(h) = history.as_mut() {
            shared.primary.preflight(h, db);
        }
        if next.appendonly && !old.appendonly {
            let snapshot = snapshot(db)?;
            let mut journal = journal::Journal::create(&next)?;
            let obsolete = journal.install(&snapshot)?;
            let mut state = self.state.lock().unwrap();
            state.aof = Some(journal);
            state.aof_generation = state.aof_generation.wrapping_add(1);
            drop(state);
            journal::cleanup(obsolete);
            self.recording.store(true, Ordering::Release);
            self.start_sync_worker()?;
            self.durable_offset.store(
                history.as_ref().map_or(0, |h| h.offset()),
                Ordering::Release,
            );
        } else if !next.appendonly && old.appendonly {
            self.fsync()?;
            let mut state = self.state.lock().unwrap();
            state.aof = None;
            state.aof_generation = state.aof_generation.wrapping_add(1);
            self.note_recording(&state);
            self.durable_offset.store(-1, Ordering::Release);
        }
        self.configure_options(next, old.fsync)
    }

    fn configure_options(self: &Arc<Self>, next: Options, previous_fsync: Fsync) -> io::Result<()> {
        let sync =
            next.appendonly && next.fsync == Fsync::Always && previous_fsync != Fsync::Always;
        let maintenance = next.appendonly || next.backup_sealed_ttl != 0;
        *self.options.lock().unwrap() = next;
        if maintenance {
            self.start_sync_worker()?;
        }
        if sync
            && !CONFIG_FLUSH.with(|pending| {
                if pending.get().is_some() {
                    pending.set(Some(true));
                    true
                } else {
                    false
                }
            })
        {
            // A policy-only command can have an older unsynced tail even when
            // it publishes no new data. Acknowledge that prefix before reply.
            self.fsync()?;
        }
        Ok(())
    }

    /// Runs after the native transaction has committed and before its reply.
    pub(crate) fn append(&self, payload: &[u8], offset: i64) -> io::Result<()> {
        if !self.recording() {
            return Ok(());
        }
        let policy = self.options.lock().unwrap().fsync;
        let mut state = self.state.lock().unwrap();
        if let Some(error) = &state.error {
            return Err(io::Error::other(error.clone()));
        }
        if payload.is_empty() {
            return Ok(());
        }
        let result = (|| {
            if let Some(journal) = &mut state.aof {
                journal.append(payload, offset)?;
            }
            if let Some(journal) = &mut state.rewrite {
                journal.append(payload, offset)?;
            }
            if let Some(writer) = &mut state.backup.writer {
                writer.write_all(payload)?;
            }
            Ok::<_, io::Error>(())
        })();
        if let Err(error) = &result {
            state.error = Some(error.to_string());
            self.failed.store(true, Ordering::Release);
        }
        result?;
        if state.aof.is_some() {
            let sequence = self.sequence.fetch_add(1, Ordering::AcqRel) + 1;
            if policy == Fsync::Always {
                let result = state.aof.as_mut().unwrap().sync();
                if let Err(error) = &result {
                    state.error = Some(error.to_string());
                    self.failed.store(true, Ordering::Release);
                }
                result?;
                self.durable.store(sequence, Ordering::Release);
                self.durable_offset.store(offset, Ordering::Release);
            }
        }
        Ok(())
    }
    pub(crate) fn fsync(&self) -> io::Result<()> {
        let (file, generation, sequence, offset, upstream) = {
            let state = self.state.lock().unwrap();
            if let Some(error) = &state.error {
                return Err(io::Error::other(error.clone()));
            }
            let Some(journal) = &state.aof else {
                return Ok(());
            };
            (
                journal.sync_handle()?,
                state.aof_generation,
                self.sequence(),
                journal.offset,
                state.upstream_offset,
            )
        };
        // The acknowledged prefix was fully written before taking this handle.
        // Concurrent appends may also become durable; never claim those here.
        let result = file.sync_all();
        let mut state = self.state.lock().unwrap();
        if state.aof_generation == generation && state.aof.is_some() {
            if let Err(error) = result {
                state.error = Some(error.to_string());
                self.failed.store(true, Ordering::Release);
                return Err(error);
            }
            self.durable_offset.fetch_max(offset, Ordering::AcqRel);
            self.durable.fetch_max(sequence, Ordering::AcqRel);
            self.upstream_durable.fetch_max(upstream, Ordering::AcqRel);
        }
        Ok(())
    }

    fn start_sync_worker(self: &Arc<Self>) -> io::Result<()> {
        if self.sync_worker.swap(true, Ordering::AcqRel) {
            return Ok(());
        }
        let owner = Arc::downgrade(self);
        std::thread::Builder::new()
            .name("nazo-aof-sync".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(Duration::from_secs(1));
                    let Some(owner) = owner.upgrade() else {
                        break;
                    };
                    let sync = owner.options.lock().unwrap().fsync == Fsync::EverySecond;
                    if sync {
                        let _ = owner.fsync();
                    }
                    let ttl = owner.options.lock().unwrap().backup_sealed_ttl;
                    if ttl != 0 {
                        let mut state = owner.state.lock().unwrap();
                        if state.backup.phase == "sealed"
                            && now().saturating_sub(state.backup.ended) >= ttl
                        {
                            Self::clear_backup_files(&mut state);
                            state.backup = Backup {
                                generation: state.backup.generation.wrapping_add(1),
                                ..Default::default()
                            };
                        }
                    }
                }
            })
            .inspect_err(|error| {
                self.sync_worker.store(false, Ordering::Release);
                self.poison(error);
            })?;
        Ok(())
    }
    fn spawn(self: &Arc<Self>, job: Job) -> io::Result<()> {
        let generation = self.state.lock().unwrap().backup.generation;
        self.spawn_at(job, generation)
    }
    fn spawn_at(self: &Arc<Self>, job: Job, generation: u64) -> io::Result<()> {
        if DEFERRED.with_borrow_mut(|pending| {
            if let Some(pending) = pending {
                pending.push((self.clone(), job, generation));
                true
            } else {
                false
            }
        }) {
            return Ok(());
        }
        let execute = self
            .execute
            .get()
            .ok_or_else(|| io::Error::other("background persistence unavailable"))?
            .clone();
        let owner = self.clone();
        let epoch = {
            let mut state = self.state.lock().unwrap();
            state.job_started = true;
            state.background_epoch
        };
        *self.background.lock().unwrap() += 1;
        let running = Background(self.clone());
        std::thread::Builder::new()
            .name("nazo-persistence".into())
            .spawn(move || {
                let _running = running;
                let result = execute(job, generation, epoch);
                let next = {
                    let mut state = owner.state.lock().unwrap();
                    state.job = None;
                    state.job_started = false;
                    match job {
                        _ if state.background_epoch != epoch => {}
                        Job::Save => {
                            state.last_save_ok = result.is_ok();
                            if result.is_ok() {
                                state.last_save = now();
                            }
                        }
                        Job::Rewrite => state.last_rewrite_ok = result.is_ok(),
                        Job::Backup if state.backup.generation == generation => {
                            if let Err(e) = &result {
                                state.backup.phase = "failed";
                                state.backup.error = e.to_string();
                                Self::clear_backup_files(&mut state);
                            }
                        }
                        Job::Backup => {}
                    }
                    if let Err(error) = &result {
                        eprintln!("persistence {job:?}: {error}");
                    }
                    owner.note_recording(&state);
                    Self::next_job(&mut state)
                };
                if let Some(next) = next {
                    let _ = owner.spawn(next);
                }
            })
            .inspect_err(|_| {
                let mut state = self.state.lock().unwrap();
                if state.background_epoch == epoch {
                    state.job = None;
                    state.job_started = false;
                }
            })?;
        Ok(())
    }

    pub(crate) fn command(
        self: &Arc<Self>,
        db: &impl Engine,
        shared: &Waiters,
        a: Args<'_>,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<bool> {
        let name = a.at(0);
        if !is_command(name) {
            return Ok(false);
        }
        if !valid_arity(a, out) {
            return Ok(true);
        }
        if name.eq_ignore_ascii_case(b"MODULE") {
            modules::command(&self.options(), a, version, out);
            return Ok(true);
        }
        if name.eq_ignore_ascii_case(b"LASTSAVE") {
            if a.len() == 1 {
                resp::int(out, self.state.lock().unwrap().last_save as i64);
            } else {
                resp::wrong_arity(out, name);
            }
        } else if name.eq_ignore_ascii_case(b"SAVE") {
            if a.len() != 1 {
                resp::wrong_arity(out, name);
                return Ok(true);
            }
            let mut state = self.state.lock().unwrap();
            if state.job == Some(Job::Save) {
                resp::error(out, "-ERR Background save already in progress");
                return Ok(true);
            }
            drop(state);
            let options = self.options();
            let result = snapshot(db)
                .and_then(|bytes| atomic_write(&options.directory.join(options.filename), &bytes));
            state = self.state.lock().unwrap();
            state.last_save_ok = result.is_ok();
            if result.is_ok() {
                state.last_save = now();
                out.extend_from_slice(resp::OK);
            } else {
                resp::error(out, "-ERR");
            }
        } else if name.eq_ignore_ascii_case(b"BGSAVE") || name.eq_ignore_ascii_case(b"BGREWRITEAOF")
        {
            let save = name.eq_ignore_ascii_case(b"BGSAVE");
            if (!save && a.len() != 1)
                || (save
                    && (a.len() > 2 || a.len() == 2 && !a.at(1).eq_ignore_ascii_case(b"SCHEDULE")))
            {
                if save {
                    resp::error(out, "-ERR syntax error");
                } else {
                    resp::wrong_arity(out, name);
                }
                return Ok(true);
            }
            let job = if save { Job::Save } else { Job::Rewrite };
            let mut state = self.state.lock().unwrap();
            let in_exec = DEFERRED.with_borrow(Option::is_some);
            if state.job == Some(job) && !state.job_started && in_exec {
                out.extend_from_slice(if save {
                    b"+Background saving scheduled\r\n"
                } else {
                    b"+Background append only file rewriting scheduled\r\n"
                });
            } else if !save && state.backup.active() {
                state.scheduled_rewrite = true;
                out.extend_from_slice(b"+Background append only file rewriting scheduled\r\n");
            } else if state.job == Some(job) {
                resp::error(
                    out,
                    if save {
                        "-ERR Background save already in progress"
                    } else {
                        "-ERR Background append only file rewriting already in progress"
                    },
                );
            } else if state.job.is_some() {
                if !save || a.len() == 2 || in_exec {
                    if save {
                        state.scheduled_save = true;
                    } else {
                        state.scheduled_rewrite = true;
                    }
                    out.extend_from_slice(if save {
                        b"+Background saving scheduled\r\n"
                    } else {
                        b"+Background append only file rewriting scheduled\r\n"
                    });
                } else {
                    resp::error(
                        out,
                        if save {
                            "-ERR Another child process is active (AOF?): can't BGSAVE right now. Use BGSAVE SCHEDULE in order to schedule a BGSAVE whenever possible."
                        } else {
                            "-ERR Background append only file rewriting already in progress"
                        },
                    );
                }
            } else {
                state.job = Some(job);
                state.job_started = false;
                drop(state);
                if !save {
                    shared.primary.enable(db)?;
                }
                self.spawn(job)?;
                out.extend_from_slice(if in_exec {
                    if save {
                        b"+Background saving scheduled\r\n"
                    } else {
                        b"+Background append only file rewriting scheduled\r\n"
                    }
                } else if save {
                    b"+Background saving started\r\n"
                } else {
                    b"+Background append only file rewriting started\r\n"
                });
            }
        } else if name.eq_ignore_ascii_case(b"BACKUP") {
            self.backup(db, shared, a, version, out)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn backup(
        self: &Arc<Self>,
        db: &impl Engine,
        shared: &Waiters,
        a: Args<'_>,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) -> io::Result<()> {
        if a.len() == 2 && a.at(1).eq_ignore_ascii_case(b"HELP") {
            help(
                out,
                &[
                    "BACKUP <subcommand> [<arg> [value] [opt] ...]. Subcommands are:",
                    "START",
                    "    Start a new backup into the configured 'backupdirname'.",
                    "SEAL",
                    "    Freeze the current backup (BASE + INCR + manifest).",
                    "ABORT",
                    "    Cancel a backup that has not been sealed yet.",
                    "CLEANUP",
                    "    Remove a sealed backup's files and return to idle.",
                    "STATUS",
                    "    Report the current backup state.",
                    "LIST",
                    "    List the immutable files pinned so far.",
                    "HELP",
                    "    Return this help.",
                    "HELP",
                    "    Print this help.",
                ],
            );
            return Ok(());
        }
        if a.len() != 2 {
            resp::unknown_command(out, a);
            return Ok(());
        }
        let sub = a.at(1);
        let mut state = self.state.lock().unwrap();
        if sub.eq_ignore_ascii_case(b"STATUS") {
            out.extend_from_slice(if version == RespVersion::Resp3 {
                b"%4\r\n"
            } else {
                b"*8\r\n"
            });
            for (key, value) in [
                (b"state".as_slice(), state.backup.phase()),
                (b"error", state.backup.error.as_str()),
            ] {
                resp::bulk(out, Some(key));
                resp::bulk(out, Some(value.as_bytes()));
            }
            for (key, value) in [
                (b"start_time".as_slice(), state.backup.started),
                (b"end_time", state.backup.ended),
            ] {
                resp::bulk(out, Some(key));
                resp::int(out, value as i64);
            }
        } else if sub.eq_ignore_ascii_case(b"LIST") {
            let paths: Vec<_> = [
                &state.backup.base,
                &state.backup.incr,
                &state.backup.manifest,
            ]
            .into_iter()
            .flatten()
            .collect();
            out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', paths.len() as i64));
            for path in paths {
                resp::bulk(out, Some(path.to_string_lossy().as_bytes()));
            }
        } else if sub.eq_ignore_ascii_case(b"START") {
            if state.backup.active() {
                resp::error(out, "-ERR A backup is already in progress, ABORT it first");
            } else if state.backup.phase == "sealed" {
                resp::error(out, "-ERR A sealed backup exists, CLEANUP it first");
            } else {
                let path = self.options().directory.join(self.options().backupdirname);
                ensure_directory(&path)?;
                if fs::read_dir(&path)?.next().is_some() {
                    resp::error(
                        out,
                        &format!(
                            "-ERR Backup directory {} is not empty, CLEANUP it first",
                            path.display()
                        ),
                    );
                    return Ok(());
                }
                let generation = state.backup.generation + 1;
                state.backup = Backup {
                    phase: "pending",
                    generation,
                    ..Default::default()
                };
                let start = state.job.is_none();
                if start {
                    state.job = Some(Job::Backup);
                    state.job_started = false;
                }
                drop(state);
                shared.primary.enable(db)?;
                if start {
                    self.spawn(Job::Backup)?;
                }
                out.extend_from_slice(resp::OK);
            }
        } else if sub.eq_ignore_ascii_case(b"SEAL") {
            if state.backup.phase != "incrementing" {
                resp::error(
                    out,
                    "-ERR No backup ready to seal (must be in the incrementing state)",
                );
            } else {
                let options = self.options();
                let directory = options.directory.join(&options.backupdirname);
                let base = state.backup.base.as_ref().unwrap().clone();
                let incr = state.backup.writer_path.as_ref().unwrap().clone();
                let manifest = directory.join(format!("{}.manifest", options.appendfilename));
                state.backup.writer.as_mut().unwrap().sync_all()?;
                atomic_write(&manifest, journal::manifest(&base, &incr).as_bytes())?;
                state.backup.writer = None;
                self.note_recording(&state);
                state.backup.incr = Some(incr);
                state.backup.manifest = Some(manifest);
                state.backup.phase = "sealed";
                state.backup.ended = now();
                out.extend_from_slice(resp::OK);
                drop(state);
                self.start_pending()?;
            }
        } else if sub.eq_ignore_ascii_case(b"ABORT") {
            if !state.backup.active() {
                resp::error(out, "-ERR No backup in progress");
            } else {
                state.backup.phase = "failed";
                state.backup.error = "aborted by user".into();
                state.backup.generation += 1;
                Self::clear_backup_files(&mut state);
                self.note_recording(&state);
                out.extend_from_slice(resp::OK);
                drop(state);
                self.start_pending()?;
            }
        } else if sub.eq_ignore_ascii_case(b"CLEANUP") {
            if state.backup.active() {
                resp::error(out, "-ERR Backup is in progress");
            } else {
                let options = self.options();
                let directory = options.directory.join(options.backupdirname);
                if directory.is_dir() {
                    for entry in fs::read_dir(&directory)? {
                        let entry = entry?;
                        if entry.file_type()?.is_file() {
                            fs::remove_file(entry.path())?;
                        }
                    }
                    sync_directory(&directory)?;
                }
                state.backup = Backup {
                    generation: state.backup.generation + 1,
                    ..Default::default()
                };
                out.extend_from_slice(resp::OK);
                drop(state);
                self.start_pending()?;
            }
        } else {
            resp::unknown_command(out, a);
        }
        Ok(())
    }

    pub(crate) fn info(&self) -> String {
        use std::fmt::Write as _;
        let configured = self.enabled();
        let state = self.state.lock().unwrap();
        // BACKUP owns a temporary recording stream without changing CONFIG or
        // WAITAOF eligibility. A queued stop has already ended that logical
        // stream even though its file stays private until the native commit.
        let running = configured
            || !pending::stopped(self)
                && matches!(state.backup.phase, "snapshotting" | "incrementing");
        let (rewrite, scheduled) = pending::rewrite_status(self).unwrap_or((
            matches!(state.job, Some(Job::Rewrite | Job::Backup)),
            state.scheduled_rewrite,
        ));
        let mut info = format!(
            "# Persistence\r\nloading:0\r\nrdb_bgsave_in_progress:{}\r\nrdb_last_save_time:{}\r\nrdb_last_bgsave_status:{}\r\nrdb_bgsave_scheduled:{}\r\naof_enabled:{}\r\naof_rewrite_in_progress:{}\r\naof_rewrite_scheduled:{}\r\naof_last_bgrewrite_status:{}\r\naof_last_write_status:{}\r\n",
            u8::from(state.job == Some(Job::Save)),
            state.last_save,
            if state.last_save_ok { "ok" } else { "err" },
            u8::from(state.scheduled_save),
            u8::from(running),
            u8::from(rewrite),
            u8::from(scheduled),
            if state.last_rewrite_ok { "ok" } else { "err" },
            if state.error.is_none() { "ok" } else { "err" },
        );
        if configured {
            write!(
                info,
                "aof_current_size:{}\r\n",
                state.aof.as_ref().map_or(0, |a| a.size)
            )
            .unwrap();
        }
        info
    }

    pub(crate) fn shutdown(
        &self,
        db: &impl Engine,
        shared: &Waiters,
        save: bool,
        force: bool,
    ) -> io::Result<()> {
        {
            let mut state = self.state.lock().unwrap();
            state.background_epoch = state.background_epoch.wrapping_add(1);
            state.scheduled_save = false;
            state.scheduled_rewrite = false;
            if state.backup.active() {
                state.backup.generation = state.backup.generation.wrapping_add(1);
                state.backup.phase = "failed";
                state.backup.error = "server shutdown".into();
                Self::clear_backup_files(&mut state);
            }
            self.note_recording(&state);
        }
        // Cancelled owners must drop their temporary files before the server
        // exits. Never wait with history/state held: a rewrite may be finishing
        // its manifest switch under those same locks.
        let mut background = self.background.lock().unwrap();
        while *background != 0 {
            background = self.background_done.wait(background).unwrap();
        }
        drop(background);
        let mut history = shared.primary.lock_if_active();
        if let Some(history) = history.as_mut() {
            shared.primary.capture(history, db);
        }
        let mut result = db.barrier().map(|_| ());
        if let Err(error) = self.fsync()
            && result.is_ok()
        {
            result = Err(error);
        }
        if save {
            let options = self.options();
            let saved = snapshot(db)
                .and_then(|bytes| atomic_write(&options.directory.join(options.filename), &bytes));
            let mut state = self.state.lock().unwrap();
            state.last_save_ok = saved.is_ok();
            if saved.is_ok() {
                state.last_save = now();
            }
            if let Err(error) = saved
                && result.is_ok()
            {
                result = Err(error);
            }
        }
        if force {
            if let Err(error) = result {
                eprintln!("forced shutdown: {error}");
            }
            Ok(())
        } else {
            result
        }
    }
}

struct Background(Arc<Persistence>);
impl Drop for Background {
    fn drop(&mut self) {
        let mut active = self.0.background.lock().unwrap();
        *active -= 1;
        self.0.background_done.notify_all();
    }
}

pub(crate) fn bind<E: Engine + Send + Sync + 'static>(
    db: &Arc<E>,
    shared: &Arc<Waiters>,
) -> io::Result<()> {
    let persistence = &shared.persistence;
    let options = persistence.options();
    journal::recover(&**db, shared, &options)?;
    shared.primary.persistence(persistence.clone());
    if options.appendonly {
        shared.primary.enable(&**db)?;
        let journal = journal::Journal::open(&options)?
            .unwrap_or_else(|| unreachable!("recovery creates enabled journal"));
        persistence.state.lock().unwrap().aof = Some(journal);
        persistence.recording.store(true, Ordering::Release);
        persistence.durable_offset.store(0, Ordering::Release);
    }
    if options.appendonly || options.backup_sealed_ttl != 0 {
        persistence.start_sync_worker()?;
    }
    let backend = Arc::downgrade(db);
    let waiters = Arc::downgrade(shared);
    persistence
        .execute
        .set(Arc::new(move |job, generation, epoch| {
            let db = backend.upgrade().ok_or(io::ErrorKind::NotConnected)?;
            let shared = waiters.upgrade().ok_or(io::ErrorKind::NotConnected)?;
            run_job(&*db, &shared, job, generation, epoch)
        }))
        .map_err(|_| io::Error::other("persistence already bound"))?;
    crate::shutdown::bind(db, shared)?;
    Ok(())
}
fn run_job(
    db: &impl Engine,
    shared: &Waiters,
    job: Job,
    generation: u64,
    background_epoch: u64,
) -> io::Result<()> {
    let owner = &shared.persistence;
    let options = owner.options();
    if owner.state.lock().unwrap().background_epoch != background_epoch {
        return Ok(());
    }
    let mut history = shared.primary.lock_if_active();
    if let Some(h) = history.as_mut() {
        shared.primary.preflight(h, db);
    }
    if job == Job::Backup {
        let state = owner.state.lock().unwrap();
        if state.backup.phase != "pending" || state.backup.generation != generation {
            return Ok(());
        }
    }
    let bytes = snapshot(db)?;
    let mut destination = None;
    let mut backup_file = None;
    let aof_generation;
    {
        let mut state = owner.state.lock().unwrap();
        aof_generation = state.aof_generation;
        match job {
            Job::Save => {}
            Job::Rewrite => {
                let journal = journal::Journal::create(&options)?;
                destination = Some(journal.base.clone());
                state.rewrite = Some(journal);
            }
            Job::Backup => {
                if state.backup.phase != "pending" || state.backup.generation != generation {
                    return Ok(());
                }
                let directory = options.directory.join(&options.backupdirname);
                ensure_directory(&directory)?;
                let incr =
                    directory.join(format!("{}.{generation}.incr.aof", options.appendfilename));
                let file = OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&incr)?;
                sync_directory(&directory)?;
                state.backup.writer = Some(file);
                state.backup.writer_path = Some(incr);
                state.backup.phase = "snapshotting";
                state.backup.started = now();
                let base =
                    directory.join(format!("{}.{generation}.base.rdb", options.appendfilename));
                let file = AtomicFile::new(&base)?;
                state.backup.temporary = Some(file.temporary.clone());
                backup_file = Some(file);
                destination = Some(base);
            }
        }
        owner.note_recording(&state);
    }
    drop(history);
    match job {
        Job::Save => {
            let mut file = AtomicFile::new(&options.directory.join(options.filename))?;
            file.write(&bytes)?;
            let state = owner.state.lock().unwrap();
            if state.background_epoch != background_epoch {
                return Ok(());
            }
            file.publish()
        }
        Job::Rewrite => {
            // Appends continue into both the current journal and rewrite suffix
            // while this large base is written. Only the final manifest switch
            // needs the command boundary and coordinator lock again.
            let base = destination.unwrap();
            if let Err(error) = atomic_write(&base, &bytes) {
                let mut state = owner.state.lock().unwrap();
                let failed = state.rewrite.take();
                owner.note_recording(&state);
                drop(state);
                if let Some(failed) = failed {
                    let paths = vec![failed.base.clone(), failed.incr.clone()];
                    drop(failed);
                    journal::cleanup(paths);
                }
                return Err(error);
            }
            let mut history = shared.primary.lock_if_active();
            if let Some(h) = history.as_mut() {
                shared.primary.preflight(h, db);
            }
            let appendonly = owner.enabled();
            let mut state = owner.state.lock().unwrap();
            let mut journal = state
                .rewrite
                .take()
                .ok_or_else(|| io::Error::other("rewrite cancelled"))?;
            if state.aof_generation != aof_generation || state.background_epoch != background_epoch
            {
                let abandoned = vec![journal.base.clone(), journal.incr.clone()];
                owner.note_recording(&state);
                drop(state);
                drop(history);
                drop(journal);
                journal::cleanup(abandoned);
                return Ok(());
            }
            journal.size = journal.size.saturating_add(bytes.len() as u64);
            let obsolete = match journal.publish() {
                Ok(obsolete) => obsolete,
                Err(error) => {
                    // A directory fsync failure can follow a successful rename.
                    // Keep both generations and stop accepting AOF writes: it
                    // is unsafe to guess which manifest survived a crash.
                    if state.aof.is_some() {
                        state.error = Some(error.to_string());
                        owner.failed.store(true, Ordering::Release);
                    }
                    owner.note_recording(&state);
                    return Err(error);
                }
            };
            if appendonly {
                owner
                    .durable_offset
                    .store(journal.offset, Ordering::Release);
                state.aof = Some(journal);
                state.aof_generation = state.aof_generation.wrapping_add(1);
                owner.durable.store(owner.sequence(), Ordering::Release);
                owner
                    .upstream_durable
                    .store(state.upstream_offset, Ordering::Release);
            }
            owner.note_recording(&state);
            drop(state);
            drop(history);
            journal::cleanup(obsolete);
            Ok(())
        }
        Job::Backup => {
            let base = destination.unwrap();
            let mut file = backup_file.unwrap();
            let result = file.write(&bytes);
            let mut state = owner.state.lock().unwrap();
            if state.backup.generation == generation && state.backup.phase == "snapshotting" {
                result?;
                state.backup.base = Some(base);
                file.publish()?;
                state.backup.temporary = None;
                state.backup.phase = "incrementing";
            }
            Ok(())
        }
    }
}
fn snapshot(db: &impl Engine) -> io::Result<Vec<u8>> {
    db.command_scope(|read| {
        Ok((
            Vec::new(),
            crate::replication::primary::State::snapshot(read)?,
        ))
    })
}
fn help(out: &mut Vec<u8>, lines: &[&str]) {
    out.extend_from_slice(resp::numeric_line(&mut [0; 24], b'*', lines.len() as i64));
    for line in lines {
        out.push(b'+');
        out.extend_from_slice(line.as_bytes());
        out.extend_from_slice(b"\r\n");
    }
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub(crate) fn sync_directory(path: &Path) -> io::Result<()> {
    let mut options = OpenOptions::new();
    #[cfg(not(windows))]
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // FlushFileBuffers requires a handle opened with write access.
        options.write(true).custom_flags(0x0200_0000); // FILE_FLAG_BACKUP_SEMANTICS
    }
    options.open(path)?.sync_all()
}
pub(crate) fn ensure_directory(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    // A previous attempt can create a directory then fail before syncing its
    // parent's new name. Existing paths alone cannot prove durable ancestry.
    // Establish the same chain used by the native journal before publishing
    // a snapshot or a manifest beneath this directory.
    for parent in fs::canonicalize(path)?.ancestors().skip(1) {
        sync_directory(parent)?;
    }
    Ok(())
}
fn atomic_write(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = AtomicFile::new(path)?;
    file.write(contents)?;
    file.publish()
}
struct AtomicFile {
    temporary: PathBuf,
    target: PathBuf,
    file: Option<File>,
}
impl AtomicFile {
    fn new(path: &Path) -> io::Result<Self> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("missing persistence directory"))?;
        ensure_directory(parent)?;
        let temporary = parent.join(format!(
            ".nazo-{}-{}.tmp",
            std::process::id(),
            crate::replication::primary::id()
        ));
        let file = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&temporary)?;
        Ok(Self {
            temporary,
            target: path.to_owned(),
            file: Some(file),
        })
    }
    fn write(&mut self, contents: &[u8]) -> io::Result<()> {
        let file = self.file.as_mut().unwrap();
        file.write_all(contents)?;
        file.sync_all()
    }
    fn publish(mut self) -> io::Result<()> {
        self.file.take();
        fs::rename(&self.temporary, &self.target)?;
        sync_directory(self.target.parent().unwrap())
    }
}
impl Drop for AtomicFile {
    fn drop(&mut self) {
        self.file.take();
        let _ = fs::remove_file(&self.temporary);
    }
}
