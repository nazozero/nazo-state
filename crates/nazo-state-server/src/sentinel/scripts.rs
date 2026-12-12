use crate::{resp, resp_codec::RespVersion};
use std::{
    collections::VecDeque,
    io,
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Queue(Mutex<State>);
#[derive(Default)]
struct State {
    jobs: VecDeque<Job>,
    stopped: bool,
    #[cfg(test)]
    reject_reap_once: bool,
    #[cfg(test)]
    reject_poll_once: bool,
}
struct Job {
    args: Vec<String>,
    child: Option<Child>,
    at: Instant,
    attempts: u32,
}
impl Queue {
    pub(super) fn push(&self, args: Vec<String>) {
        let mut state = self.0.lock().unwrap();
        if state.stopped {
            return;
        }
        let q = &mut state.jobs;
        if q.len() >= 256 {
            if let Some(i) = q.iter().position(|j| j.child.is_none()) {
                q.remove(i);
            } else {
                return;
            }
        }
        q.push_back(Job {
            args,
            child: None,
            at: Instant::now(),
            attempts: 0,
        });
    }
    pub(super) fn counts(&self) -> (usize, usize) {
        let state = self.0.lock().unwrap();
        let q = &state.jobs;
        (q.iter().filter(|j| j.child.is_some()).count(), q.len())
    }
    pub(super) fn tick(&self, max_runtime: u64, retry_delay: u64) {
        let mut state = self.0.lock().unwrap();
        if state.stopped {
            return;
        }
        #[cfg(test)]
        let mut reject_poll = std::mem::take(&mut state.reject_poll_once);
        let q = &mut state.jobs;
        let mut active = q.iter().filter(|j| j.child.is_some()).count();
        q.retain_mut(|job| {
            if let Some(child) = job.child.as_mut() {
                if job.at.elapsed() >= Duration::from_millis(max_runtime) {
                    let _ = child.kill();
                }
                #[cfg(not(test))]
                let status = child.try_wait();
                #[cfg(test)]
                let status = if std::mem::take(&mut reject_poll) {
                    Err(io::Error::other("controlled script poll failure"))
                } else {
                    child.try_wait()
                };
                match status {
                    Ok(None) => return true,
                    Ok(Some(status)) => {
                        active -= 1;
                        job.child = None;
                        if (status.code().is_none() || status.code() == Some(1))
                            && job.attempts < 10
                        {
                            let delay = retry_delay
                                .saturating_mul(1u64 << job.attempts.saturating_sub(1).min(9));
                            job.at = Instant::now() + Duration::from_millis(delay);
                            return true;
                        }
                        return false;
                    }
                    // A poll error is not process exit. Keep its owner and
                    // active slot so a later tick or terminal join can reap it.
                    Err(_) => return true,
                }
            }
            if active < 16 && Instant::now() >= job.at {
                job.attempts += 1;
                match Command::new(&job.args[0])
                    .args(&job.args[1..])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    Ok(child) => {
                        job.child = Some(child);
                        job.at = Instant::now();
                        active += 1;
                    }
                    Err(_) => {
                        if job.attempts >= 10 {
                            return false;
                        }
                        job.at = Instant::now() + Duration::from_millis(retry_delay);
                    }
                }
            }
            true
        });
    }
    pub(super) fn reply(&self, version: RespVersion, out: &mut Vec<u8>) {
        let state = self.0.lock().unwrap();
        let q = &state.jobs;
        super::array(out, q.len());
        for j in q.iter() {
            out.extend_from_slice(if version == RespVersion::Resp3 {
                b"%5\r\n"
            } else {
                b"*10\r\n"
            });
            resp::bulk(out, Some(b"argv"));
            super::array(out, j.args.len());
            for a in &j.args {
                resp::bulk(out, Some(a.as_bytes()));
            }
            resp::bulk(out, Some(b"flags"));
            resp::bulk(
                out,
                Some(if j.child.is_some() {
                    b"running"
                } else {
                    b"scheduled"
                }),
            );
            resp::bulk(out, Some(b"pid"));
            resp::bulk(
                out,
                Some(j.child.as_ref().map_or(0, Child::id).to_string().as_bytes()),
            );
            resp::bulk(
                out,
                Some(if j.child.is_some() {
                    b"run-time"
                } else {
                    b"run-delay"
                }),
            );
            let millis = if j.child.is_some() {
                j.at.elapsed()
            } else {
                j.at.saturating_duration_since(Instant::now())
            }
            .as_millis();
            resp::bulk(out, Some(millis.to_string().as_bytes()));
            resp::bulk(out, Some(b"retry-num"));
            resp::bulk(out, Some(j.attempts.to_string().as_bytes()));
        }
    }

    pub(super) fn request_stop(&self) {
        // Serialize the terminal admission point with the existing spawn
        // section. Recover poisoned state so live children retain an owner.
        let mut state = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        state.stopped = true;
        for job in &mut state.jobs {
            if let Some(child) = job.child.as_mut() {
                let _ = child.kill();
            }
        }
    }

    /// Only the lifecycle join winner calls this, after monitor termination.
    /// Do not hold even the queue mutex across wait; failed children stay owned.
    pub(super) fn join(&self) -> io::Result<()> {
        let mut state = self.0.lock().unwrap_or_else(|poison| poison.into_inner());
        state.stopped = true;
        #[cfg(test)]
        let mut reject_reap = std::mem::take(&mut state.reject_reap_once);
        let mut jobs = std::mem::take(&mut state.jobs);
        drop(state);
        let mut error = None;
        for job in &mut jobs {
            if let Some(child) = job.child.as_mut() {
                #[cfg(not(test))]
                let result = reap(child);
                #[cfg(test)]
                let result = if std::mem::take(&mut reject_reap) {
                    Err(io::Error::new(
                        io::ErrorKind::WouldBlock,
                        "controlled script reap failure",
                    ))
                } else {
                    reap(child)
                };
                match result {
                    Ok(_) => job.child = None,
                    Err(failure) => {
                        error.get_or_insert(failure);
                    }
                }
            }
        }
        jobs.retain(|job| job.child.is_some());
        if !jobs.is_empty() {
            self.0
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .jobs
                .extend(jobs);
        }
        error.map_or(Ok(()), Err)
    }
}

fn reap(child: &mut Child) -> io::Result<()> {
    if child.try_wait()?.is_none() {
        if let Err(error) = child.kill() {
            // A previous stop may have completed between poll and kill.
            if child.try_wait()?.is_some() {
                return Ok(());
            }
            return Err(error);
        }
        child.wait()?;
    }
    Ok(())
}

impl Drop for Queue {
    fn drop(&mut self) {
        let state = self
            .0
            .get_mut()
            .unwrap_or_else(|poison| poison.into_inner());
        for j in &mut state.jobs {
            if let Some(child) = j.child.as_mut() {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

#[cfg(test)]
#[path = "script_lifecycle_tests.rs"]
mod lifecycle_tests;
