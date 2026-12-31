//! Independent RDB snapshots and native-store shutdown barriers.
//!
//! TCP append options select the native WAL policy. Redis AOF files
//! and rewrite generations are deliberately unsupported and
//! never become another recovery root or a sink on the command hot path.
mod backup;
mod modules;
#[cfg(test)]
#[path = "../tests/unit/persistence/tests.rs"]
mod tests;

use crate::{
    engine::{Engine, EngineSource},
    resp::{self, Args},
    resp_codec::RespVersion,
    session::Waiters,
};
use std::{
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) const AOF_UNSUPPORTED: &str =
    "-ERR Redis AOF persistence is not supported; use native NazoState persistence";

#[derive(Clone)]
pub(crate) struct Options {
    #[cfg(feature = "disk")]
    pub(crate) disk: bool,
    pub(crate) appendonly: Option<bool>,
    pub(crate) appendfsync: Option<Fsync>,
    ack_after_write: Option<bool>,
    pub(crate) directory: PathBuf,
    pub(crate) filename: String,
    backup_dir: String,
    backup_ttl: u64,
    pub(crate) module_command: bool,
    pub(crate) shutdown_timeout: u64,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            #[cfg(feature = "disk")]
            disk: false,
            appendonly: None,
            appendfsync: None,
            ack_after_write: None,
            directory: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            filename: "dump.rdb".into(),
            backup_dir: "backupdir".into(),
            backup_ttl: 0,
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
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Fsync {
    No,
    Everysec,
    Always,
}

impl Fsync {
    fn name(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Everysec => "everysec",
            Self::Always => "always",
        }
    }
}

impl Options {
    #[cfg(feature = "disk")]
    pub(crate) fn validate_disk_filename(&self) -> Result<(), &'static str> {
        // CONFIG SET can move the snapshot directory after startup.
        if ["state.wal", "disk.tmp", ".lock"]
            .iter()
            .any(|name| self.filename.eq_ignore_ascii_case(name))
        {
            return Err("dbfilename is reserved by disk storage");
        }
        Ok(())
    }

    pub(crate) fn ack_after_write(&self) -> bool {
        match self.appendfsync {
            Some(Fsync::Always) => true,
            Some(Fsync::Everysec) => self.ack_after_write.unwrap_or(false),
            Some(Fsync::No) | None => self.ack_after_write.unwrap_or(true),
        }
    }

    pub(crate) fn resolve(
        &mut self,
        path: Option<PathBuf>,
    ) -> Result<Option<(PathBuf, Fsync)>, String> {
        let Some(path) = path else {
            if self.appendonly == Some(true) {
                return Err("--appendonly yes requires a WAL directory".into());
            }
            if self.appendfsync.is_some() || self.ack_after_write.is_some() {
                return Err("WAL options require an enabled WAL".into());
            }
            return Ok(None);
        };
        if self.appendonly == Some(false) {
            return Err("--appendonly no conflicts with a WAL directory".into());
        }
        self.appendonly = Some(true);
        #[cfg(feature = "disk")]
        if self.disk {
            if self.ack_after_write == Some(false)
                || self
                    .appendfsync
                    .is_some_and(|policy| policy != Fsync::Always)
            {
                return Err("disk storage requires synchronous commits".into());
            }
            self.validate_disk_filename()?;
            self.appendfsync = Some(Fsync::Always);
        }
        let policy = *self.appendfsync.get_or_insert(Fsync::Everysec);
        Ok(Some((path, policy)))
    }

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
        let unsupported = || Err(AOF_UNSUPPORTED.trim_start_matches("-ERR ").to_owned());
        Some(match name {
            b"appendonly" if !runtime => yes_no().map(|v| self.appendonly = Some(v)),
            b"ack-after-write" if !runtime => yes_no().map(|v| self.ack_after_write = Some(v)),
            b"appendfsync" if !runtime => [Fsync::No, Fsync::Everysec, Fsync::Always]
                .into_iter()
                .find(|f| value.eq_ignore_ascii_case(f.name().as_bytes()))
                .ok_or_else(|| "appendfsync must be no, everysec or always".to_string())
                .map(|f| self.appendfsync = Some(f)),
            b"appendonly" | b"appendfsync" | b"ack-after-write"
                if self.appendonly == Some(true) =>
            {
                Err("native WAL policy is immutable at runtime".into())
            }
            b"ack-after-write" => Err("ack-after-write requires a native WAL".into()),
            b"appendonly" => {
                yes_no().and_then(|enabled| if enabled { unsupported() } else { Ok(()) })
            }
            b"appendfsync"
            | b"aof-load-truncated"
            | b"aof-load-corrupt-tail-max-size"
            | b"aof-rewrite-incremental-fsync"
            | b"no-appendfsync-on-rewrite"
            | b"aof-use-rdb-preamble"
            | b"aof-timestamp-enabled"
            | b"aof-disable-auto-gc"
            | b"aof-rewrite-cpulist"
            | b"aof_rewrite_cpulist"
            | b"auto-aof-rewrite-percentage"
            | b"auto-aof-rewrite-min-size"
            | b"appendfilename"
            | b"appenddirname" => unsupported(),
            b"backupdirname" if runtime => Err("can't set immutable config".into()),
            b"backupdirname" => filename(value).map(|v| self.backup_dir = v),
            b"backup-sealed-ttl" => crate::config::integer(value, 0, i64::MAX as u64, false)
                .map(|v| self.backup_ttl = v),
            b"shutdown-timeout" => crate::config::integer(value, 0, i32::MAX as u64, false)
                .map(|v| self.shutdown_timeout = v),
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
            b"enable-module-command" if runtime => Err("can't set immutable config".into()),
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
        "--aof-load-corrupt-tail-max-size",
        "--aof-rewrite-incremental-fsync",
        "--no-appendfsync-on-rewrite",
        "--aof-use-rdb-preamble",
        "--aof-timestamp-enabled",
        "--aof-disable-auto-gc",
        "--aof-rewrite-cpulist",
        "--aof_rewrite_cpulist",
        "--auto-aof-rewrite-percentage",
        "--auto-aof-rewrite-min-size",
        "--shutdown-timeout",
        "--appendfilename",
        "--appenddirname",
        "--backupdirname",
        "--backup-sealed-ttl",
        "--appendfsync",
        "--ack-after-write",
        "--enable-module-command",
    ] {
        while let Some(index) = args.iter().position(|a| a == flag) {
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

type Execute = dyn Fn(u64) -> io::Result<()> + Send + Sync;
#[derive(Clone, Copy, PartialEq, Eq)]
enum Save {
    Idle,
    Foreground,
    Scheduled,
    Background,
}

struct State {
    saving: Save,
    background_epoch: u64,
    last_save: u64,
    last_save_ok: bool,
}
impl Default for State {
    fn default() -> Self {
        Self {
            saving: Save::Idle,
            background_epoch: 0,
            last_save: now(),
            last_save_ok: true,
        }
    }
}
impl State {
    fn finish_save(&mut self, success: bool) {
        self.saving = Save::Idle;
        self.last_save_ok = success;
        if success {
            self.last_save = now();
        }
    }
}

pub(crate) struct Persistence {
    options: Mutex<Options>,
    state: Mutex<State>,
    backup: Mutex<backup::Job>,
    execute: OnceLock<Arc<Execute>>,
    background: Mutex<usize>,
    background_done: Condvar,
}
impl Default for Persistence {
    fn default() -> Self {
        Self {
            options: Mutex::new(INITIAL.get().cloned().unwrap_or_default()),
            state: Mutex::default(),
            backup: Mutex::default(),
            execute: OnceLock::new(),
            background: Mutex::new(0),
            background_done: Condvar::new(),
        }
    }
}

#[cfg(feature = "replication")]
pub(crate) fn unlocked(a: Args<'_>) -> bool {
    let name = a.at(0);
    is_command(name)
        || name.eq_ignore_ascii_case(b"SHUTDOWN")
        || name.eq_ignore_ascii_case(b"CONFIG")
}
#[inline]
pub(crate) fn is_command_word(word: &[u8]) -> bool {
    matches!(
        word,
        b"SAVE" | b"BGSAVE" | b"BGREWRITEAOF" | b"LASTSAVE" | b"BACKUP" | b"MODULE"
    )
}
pub(crate) fn is_command(name: &[u8]) -> bool {
    let mut scratch = [0; 32];
    crate::engine::command_word(name, &mut scratch).is_some_and(is_command_word)
}
pub(crate) fn valid_arity(a: Args<'_>, out: &mut Vec<u8>) -> bool {
    if let Some((name, row)) = crate::commands::acl_metadata(a)
        && !row.accepts_arity(a.len())
    {
        resp::wrong_arity(out, name.as_bytes());
        return false;
    }
    true
}

// A BGSAVE queued by EXEC starts only after its native scope has released.
thread_local! { static DEFERRED: std::cell::RefCell<Option<Vec<Arc<Persistence>>>> = const { std::cell::RefCell::new(None) }; }
pub(crate) struct Batch(Option<Vec<Arc<Persistence>>>);
impl Batch {
    pub(crate) fn enter() -> Self {
        Self(DEFERRED.replace(Some(Vec::new())))
    }
}
impl Drop for Batch {
    fn drop(&mut self) {
        if let Some(jobs) = DEFERRED.replace(self.0.take()) {
            for owner in jobs {
                if let Err(error) = owner.spawn() {
                    eprintln!("snapshot schedule: {error}");
                }
            }
        }
    }
}
impl Persistence {
    pub(crate) fn options(&self) -> Options {
        self.options.lock().unwrap().clone()
    }
    pub(crate) fn config_rows(&self) -> Vec<(&'static [u8], Vec<u8>)> {
        let o = self.options();
        let ack_after_write = o.ack_after_write();
        let mut rows: Vec<(&'static [u8], Vec<u8>)> = vec![
            (b"dir", o.directory.to_string_lossy().as_bytes().to_vec()),
            (
                b"shutdown-timeout",
                o.shutdown_timeout.to_string().into_bytes(),
            ),
            (b"dbfilename", o.filename.into_bytes()),
            (b"backupdirname", o.backup_dir.into_bytes()),
            (b"backup-sealed-ttl", o.backup_ttl.to_string().into_bytes()),
            (
                b"appendonly",
                if o.appendonly == Some(true) {
                    b"yes".to_vec()
                } else {
                    b"no".to_vec()
                },
            ),
            (
                b"enable-module-command",
                if o.module_command {
                    b"yes".to_vec()
                } else {
                    b"no".to_vec()
                },
            ),
        ];
        if let Some(fsync) = o.appendfsync {
            rows.push((b"appendfsync", fsync.name().as_bytes().to_vec()));
            rows.push((
                b"ack-after-write",
                if ack_after_write {
                    b"yes".to_vec()
                } else {
                    b"no".to_vec()
                },
            ));
        }
        rows
    }
    pub(crate) fn configure(self: &Arc<Self>, next: Options) {
        let old = std::mem::replace(&mut *self.options.lock().unwrap(), next);
        if old.backup_ttl != self.options.lock().unwrap().backup_ttl {
            self.schedule_cleanup();
        }
    }
    fn spawn(self: &Arc<Self>) -> io::Result<()> {
        if DEFERRED.with_borrow_mut(|pending| {
            if let Some(pending) = pending {
                pending.push(self.clone());
                true
            } else {
                false
            }
        }) {
            return Ok(());
        }
        let execute = match self.execute.get() {
            Some(execute) => execute.clone(),
            None => {
                self.state.lock().unwrap().saving = Save::Idle;
                return Err(io::Error::other("background snapshots unavailable"));
            }
        };
        let owner = self.clone();
        let epoch = {
            let mut state = self.state.lock().unwrap();
            state.saving = Save::Background;
            state.background_epoch
        };
        *self.background.lock().unwrap() += 1;
        let running = Background(self.clone());
        std::thread::Builder::new()
            .name("nazo-snapshot".into())
            .spawn(move || {
                let _running = running;
                let result = execute(epoch);
                let mut state = owner.state.lock().unwrap();
                if state.background_epoch == epoch {
                    state.finish_save(result.is_ok());
                }
                if let Err(error) = result {
                    eprintln!("snapshot: {error}");
                }
            })
            .inspect_err(|_| {
                let mut state = self.state.lock().unwrap();
                if state.background_epoch == epoch {
                    state.saving = Save::Idle;
                }
            })?;
        Ok(())
    }

    pub(crate) fn command(
        self: &Arc<Self>,
        db: &impl Engine,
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
        if name.eq_ignore_ascii_case(b"BACKUP") {
            self.backup_command(db, a, version, out);
            return Ok(true);
        }
        if name.eq_ignore_ascii_case(b"BGREWRITEAOF") {
            resp::error(out, AOF_UNSUPPORTED);
            return Ok(true);
        }
        if name.eq_ignore_ascii_case(b"MODULE") {
            modules::command(&self.options(), a, version, out);
        } else if name.eq_ignore_ascii_case(b"LASTSAVE") {
            resp::int(out, self.state.lock().unwrap().last_save as i64);
        } else if name.eq_ignore_ascii_case(b"SAVE") || name.eq_ignore_ascii_case(b"BGSAVE") {
            let background = name.eq_ignore_ascii_case(b"BGSAVE");
            if background
                && (a.len() > 2 || a.len() == 2 && !a.at(1).eq_ignore_ascii_case(b"SCHEDULE"))
            {
                resp::error(out, "-ERR syntax error");
                return Ok(true);
            }
            // Own the destination from capture through rename. The snapshot
            // releases its storage guards before writing the file.
            let mut state = self.state.lock().unwrap();
            let in_exec = background && DEFERRED.with_borrow(Option::is_some);
            if state.saving == Save::Scheduled && in_exec {
                out.extend_from_slice(b"+Background saving scheduled\r\n");
            } else if state.saving == Save::Foreground {
                resp::error(out, "-ERR Save already in progress");
            } else if state.saving != Save::Idle {
                resp::error(out, "-ERR Background save already in progress");
            } else if background {
                state.saving = Save::Scheduled;
                drop(state);
                self.spawn()?;
                out.extend_from_slice(if in_exec {
                    b"+Background saving scheduled\r\n"
                } else {
                    b"+Background saving started\r\n"
                });
            } else {
                state.saving = Save::Foreground;
                drop(state);
                if self.save(db).is_ok() {
                    out.extend_from_slice(resp::OK);
                } else {
                    resp::error(out, "-ERR");
                }
            }
        }
        Ok(true)
    }

    fn save(&self, db: &impl Engine) -> io::Result<()> {
        let options = self.options();
        let saved = snapshot(db)
            .and_then(|bytes| atomic_write(&options.directory.join(options.filename), &bytes));
        self.state.lock().unwrap().finish_save(saved.is_ok());
        saved
    }

    pub(crate) fn info(&self) -> String {
        let state = self.state.lock().unwrap();
        format!(
            "# Persistence\r\nloading:0\r\nrdb_bgsave_in_progress:{}\r\nrdb_last_save_time:{}\r\nrdb_last_bgsave_status:{}\r\nrdb_bgsave_scheduled:0\r\naof_enabled:0\r\n",
            u8::from(matches!(state.saving, Save::Scheduled | Save::Background)),
            state.last_save,
            if state.last_save_ok { "ok" } else { "err" },
        )
    }
    pub(crate) fn shutdown(
        &self,
        db: &impl Engine,
        _shared: &Waiters,
        save: bool,
        force: bool,
    ) -> io::Result<()> {
        {
            let mut state = self.state.lock().unwrap();
            state.background_epoch = state.background_epoch.wrapping_add(1);
            state.saving = Save::Idle;
        }
        // Background snapshots release history/storage before publishing files.
        let mut background = self.background.lock().unwrap();
        while *background != 0 {
            background = self.background_done.wait(background).unwrap();
        }
        drop(background);
        #[cfg(feature = "replication")]
        let mut history = _shared.primary.lock_if_active();
        #[cfg(feature = "replication")]
        if let Some(history) = history.as_mut() {
            _shared.primary.capture(history, db);
        }
        let mut result = db.barrier().map(|_| ());
        if save
            && let Err(error) = self.save(db)
            && result.is_ok()
        {
            result = Err(error);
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

// Preserve the existing optional Memory RDB startup import. A native durable
// store has already recovered its own WAL and must never be replaced here.
#[cold]
fn recover(db: &impl Engine, shared: &Waiters, options: &Options) -> io::Result<()> {
    if db.native_durable() {
        return Ok(());
    }
    let path = options.directory.join(&options.filename);
    let metadata = match path.symlink_metadata() {
        Ok(meta) if meta.is_symlink() => path.metadata()?,
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "RDB path must be a regular file",
        ));
    }
    let _replay = crate::replay::Replay::enter();
    crate::rdb::install(db, &fs::read(path)?, shared.databases, || {})?;
    Ok(())
}

pub(crate) fn bind<E: EngineSource + Send + Sync + 'static>(
    db: &Arc<E>,
    shared: &Arc<Waiters>,
) -> io::Result<()> {
    let persistence = &shared.persistence;
    db.with_engine(|db| recover(db, shared, &persistence.options()))?;
    let backend = Arc::downgrade(db);
    let waiters = Arc::downgrade(shared);
    persistence
        .execute
        .set(Arc::new(move |epoch| {
            let db = backend.upgrade().ok_or(io::ErrorKind::NotConnected)?;
            let shared = waiters.upgrade().ok_or(io::ErrorKind::NotConnected)?;
            db.with_engine(|db| run_job(db, &shared, epoch))
        }))
        .map_err(|_| io::Error::other("snapshots already bound"))?;
    crate::shutdown::bind(db, shared)?;
    Ok(())
}
#[cold]
fn run_job(db: &impl Engine, shared: &Waiters, epoch: u64) -> io::Result<()> {
    let owner = &shared.persistence;
    let options = owner.options();
    if owner.state.lock().unwrap().background_epoch != epoch {
        return Ok(());
    }
    #[cfg(feature = "replication")]
    let mut history = shared.primary.lock_if_active();
    #[cfg(feature = "replication")]
    if let Some(history) = history.as_mut() {
        shared.primary.preflight(history, db);
    }
    let bytes = snapshot(db)?;
    #[cfg(feature = "replication")]
    drop(history);
    let mut file = AtomicFile::new(&options.directory.join(options.filename))?;
    file.write(&bytes)?;
    let state = owner.state.lock().unwrap();
    if state.background_epoch != epoch {
        return Ok(());
    }
    file.publish()
}
fn snapshot(db: &impl Engine) -> io::Result<Vec<u8>> {
    db.command_scope(|read| Ok((Vec::new(), crate::rdb::snapshot(read)?)))
}
use crate::resp::help;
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
pub(crate) fn atomic_write(path: &Path, contents: &[u8]) -> io::Result<()> {
    let mut file = AtomicFile::new(path)?;
    file.write(contents)?;
    file.publish()
}
pub(crate) struct AtomicFile {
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
        let mut options = OpenOptions::new();
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        Self::create(path, &mut options)
    }
    fn create(path: &Path, options: &mut OpenOptions) -> io::Result<Self> {
        let temporary = path.with_file_name(format!(
            ".nazo-{}-{}.tmp",
            std::process::id(),
            crate::identity::new()
        ));
        let file = options.create_new(true).write(true).open(&temporary)?;
        Ok(Self {
            temporary,
            target: path.to_owned(),
            file: Some(file),
        })
    }
    #[cfg(any(feature = "cluster", feature = "sentinel"))]
    pub(crate) fn config(
        path: &Path,
        write: impl FnOnce(&mut File) -> io::Result<()>,
    ) -> io::Result<Self> {
        // Control files require an existing parent. Never recreate a removed
        // configuration directory or publish before the keyspace commit.
        let mut pending = Self::create(path, &mut OpenOptions::new())?;
        let file = pending.file.as_mut().unwrap();
        write(file)?;
        file.sync_all()?;
        Ok(pending)
    }
    fn write(&mut self, contents: &[u8]) -> io::Result<()> {
        let file = self.file.as_mut().unwrap();
        file.write_all(contents)?;
        file.sync_all()
    }
    #[cfg(any(feature = "cluster", feature = "sentinel"))]
    pub(crate) fn publish_config(self) -> io::Result<()> {
        self.rename(cfg!(unix))
    }
    fn publish(self) -> io::Result<()> {
        self.rename(true)
    }
    fn rename(mut self, sync_parent: bool) -> io::Result<()> {
        self.file.take();
        fs::rename(&self.temporary, &self.target)?;
        if !sync_parent {
            return Ok(());
        }
        sync_directory(
            self.target
                .parent()
                .filter(|path| !path.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )
    }
}
impl Drop for AtomicFile {
    fn drop(&mut self) {
        self.file.take();
        let _ = fs::remove_file(&self.temporary);
    }
}
