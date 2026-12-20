//! The base and the seal are independently restorable. Taking a second full
//! image keeps both Memory and WAL writes free of backup-specific tracking.
use super::*;
use std::{thread, time::Duration};

const FILES: [&str; 3] = ["base.rdb", "final.rdb", "backup.manifest"];
const MANIFEST: &[u8] = b"nazo-state-backup 1\nbase base.rdb\nrestore final.rdb\n";

#[derive(Default)]
pub(super) struct Job {
    directory: PathBuf,
    // Keep the original files open so a removed inode cannot be recycled
    // before an abort, manual cleanup or expiry checks its identity.
    files: Vec<File>,
    started: u64,
    ended: u64,
    error: &'static str,
    timer: Option<thread::Thread>,
}
impl Drop for Job {
    fn drop(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.unpark();
        }
    }
}

impl Job {
    fn state(&self) -> &'static str {
        if !self.error.is_empty() {
            "failed"
        } else if self.files.len() == FILES.len() {
            "sealed"
        } else if !self.files.is_empty() {
            "incrementing"
        } else {
            "idle"
        }
    }

    fn check_directory(&self) -> io::Result<()> {
        if !fs::symlink_metadata(&self.directory)?.is_dir()
            || fs::canonicalize(&self.directory)? != self.directory
        {
            return Err(io::Error::other("unsafe backup directory"));
        }
        Ok(())
    }

    fn create(&mut self, write: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
        self.check_directory()?;
        let mut pending = AtomicFile::new(&self.directory.join(FILES[self.files.len()]))?;
        let file = pending.file.as_mut().unwrap();
        write(file)?;
        file.sync_all()?;

        self.check_directory()?;
        // Publish only complete files, without replacing a concurrent creator.
        fs::hard_link(&pending.temporary, &pending.target)?;
        self.files.push(pending.file.take().unwrap());
        drop(pending);
        sync_directory(&self.directory)
    }

    fn owns(&self, index: usize) -> io::Result<bool> {
        self.check_directory()?;
        let actual = match fs::symlink_metadata(self.directory.join(FILES[index])) {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => return Ok(false),
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(e) => return Err(e),
        };
        let original = self.files[index].metadata()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            Ok((actual.dev(), actual.ino()) == (original.dev(), original.ino()))
        }
        // The directory is administrator-controlled. Stable std has no file
        // index on Windows, so reject observable replacements conservatively.
        #[cfg(not(unix))]
        {
            Ok(actual.created()? == original.created()?
                && actual.modified()? == original.modified()?
                && actual.len() == original.len())
        }
    }

    fn cleanup(&mut self) -> io::Result<()> {
        while let Some(index) = self.files.len().checked_sub(1) {
            if self.owns(index)? {
                fs::remove_file(self.directory.join(FILES[index]))?;
            }
            self.files.pop();
        }
        Ok(())
    }

    fn fail(&mut self, reason: &'static str) {
        self.ended = now();
        self.error = reason;
        if self.cleanup().is_err() {
            self.error = "backup cleanup failed";
        }
    }

    fn status(&self, version: RespVersion, out: &mut Vec<u8>) {
        match version {
            RespVersion::Resp2 => resp::array(out, 8),
            RespVersion::Resp3 => resp::aggregate_header(out, b'%', 4),
        }
        for value in ["state", self.state(), "error", self.error, "start_time"] {
            resp::bulk(out, Some(value.as_bytes()));
        }
        resp::int(out, self.started as i64);
        resp::bulk(out, Some(b"end_time"));
        resp::int(out, self.ended as i64);
    }
}

impl Persistence {
    // No periodic checks on the event loop. Only a sealed job with a positive
    // TTL owns a timer and it never holds the service alive.
    pub(super) fn schedule_cleanup(self: &Arc<Self>) {
        let mut job = self.backup.lock().unwrap();
        if let Some(timer) = job.timer.take() {
            timer.unpark();
        }
        let ttl = self.options.lock().unwrap().backup_ttl;
        if job.state() != "sealed" || ttl == 0 {
            return;
        }
        let owner = Arc::downgrade(self);
        let deadline = job.ended.saturating_add(ttl);
        let timer = thread::Builder::new()
            .name("nazo-backup".into())
            .spawn(move || {
                loop {
                    let delay = deadline.saturating_sub(now());
                    if delay > 0 {
                        thread::park_timeout(Duration::from_secs(delay.min(86400)));
                    }
                    let Some(owner) = owner.upgrade() else { return };
                    let mut job = owner.backup.lock().unwrap();
                    if job.timer.as_ref().map(thread::Thread::id) != Some(thread::current().id()) {
                        return;
                    }
                    if now() >= deadline {
                        if job.cleanup().is_ok() {
                            *job = Job::default();
                        } else {
                            job.error = "backup cleanup failed";
                        }
                        return;
                    }
                }
            });
        match timer {
            Ok(handle) => job.timer = Some(handle.thread().clone()),
            Err(_) => job.error = "cannot schedule backup expiry",
        }
    }

    pub(super) fn backup_command(
        self: &Arc<Self>,
        db: &impl Engine,
        a: Args<'_>,
        version: RespVersion,
        out: &mut Vec<u8>,
    ) {
        let sub = a.get(1).unwrap_or_default();
        let mut job = self.backup.lock().unwrap();
        if sub.eq_ignore_ascii_case(b"STATUS") {
            return job.status(version, out);
        } else if sub.eq_ignore_ascii_case(b"LIST") {
            resp::array(out, job.files.len());
            for file in &FILES[..job.files.len()] {
                resp::bulk(
                    out,
                    Some(job.directory.join(file).as_os_str().as_encoded_bytes()),
                );
            }
            return;
        } else if sub.eq_ignore_ascii_case(b"HELP") {
            return help(
                out,
                &[
                    "BACKUP <subcommand> [<arg> [value] [opt] ...]. Available forms:",
                    "START",
                    "    Save the base RDB in backupdirname.",
                    "SEAL",
                    "    Save a full final RDB and publish the native manifest.",
                    "ABORT",
                    "    Cancel an active backup.",
                    "CLEANUP",
                    "    Remove backup files and reset the job.",
                    "STATUS",
                    "    Report the current backup state.",
                    "LIST",
                    "    List the immutable backup files.",
                    "HELP",
                    "    Show this help.",
                ],
            );
        } else if sub.eq_ignore_ascii_case(b"ABORT") {
            if job.state() != "incrementing" {
                return resp::error(out, "-ERR No backup in progress");
            }
            job.fail("aborted by user");
        } else if sub.eq_ignore_ascii_case(b"CLEANUP") {
            if job.state() == "incrementing" {
                return resp::error(out, "-ERR Backup is in progress");
            }
            if job.cleanup().is_err() {
                job.error = "backup cleanup failed";
                return resp::error(out, "-ERR Can't remove backup files");
            }
            *job = Job::default();
        } else if sub.eq_ignore_ascii_case(b"START") || sub.eq_ignore_ascii_case(b"SEAL") {
            let seal = sub.eq_ignore_ascii_case(b"SEAL");
            if seal {
                if job.state() != "incrementing" {
                    return resp::error(
                        out,
                        "-ERR No backup ready to seal (must be in the incrementing state)",
                    );
                }
            } else {
                match job.state() {
                    "incrementing" => {
                        return resp::error(
                            out,
                            "-ERR A backup is already in progress, ABORT it first",
                        );
                    }
                    "sealed" => {
                        return resp::error(out, "-ERR A sealed backup exists, CLEANUP it first");
                    }
                    _ if !job.files.is_empty() => {
                        return resp::error(out, "-ERR CLEANUP failed backup first");
                    }
                    _ => {}
                }
                let options = self.options();
                let Ok(parent) = fs::canonicalize(&options.directory) else {
                    return resp::error(out, "-ERR Can't open backup parent");
                };
                let directory = parent.join(&options.backup_dir);
                let next = Job {
                    directory,
                    started: now(),
                    files: Vec::with_capacity(FILES.len()),
                    ended: 0,
                    error: "",
                    timer: None,
                };
                if ensure_directory(&next.directory).is_err() || next.check_directory().is_err() {
                    return resp::error(out, "-ERR Can't create backup directory");
                }
                if !fs::read_dir(&next.directory).is_ok_and(|mut entries| entries.next().is_none())
                {
                    return resp::error(
                        out,
                        &format!(
                            "-ERR Backup directory {} is not empty, CLEANUP it first",
                            options.backup_dir.replace(['\r', '\n'], "?")
                        ),
                    );
                }
                *job = next;
            }
            if seal && !matches!(job.owns(0), Ok(true)) {
                job.fail("backup base missing or replaced");
                return resp::error(out, "-ERR Backup base missing or replaced");
            }
            let result = job.create(|file| crate::rdb::write_snapshot(db, file));
            if result.is_err() || seal && job.create(|file| file.write_all(MANIFEST)).is_err() {
                job.fail("backup write failed");
                return resp::error(out, "-ERR Can't write backup");
            }
            if seal {
                job.ended = now();
                drop(job);
                self.schedule_cleanup();
            }
        } else {
            return resp::unknown_command(out, a);
        }
        out.extend_from_slice(resp::OK);
    }
}
