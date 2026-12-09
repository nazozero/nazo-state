use crate::{resp, resp_codec::RespVersion};
use std::{
    collections::VecDeque,
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Queue(Mutex<VecDeque<Job>>);
struct Job {
    args: Vec<String>,
    child: Option<Child>,
    at: Instant,
    attempts: u32,
}
impl Queue {
    pub(super) fn push(&self, args: Vec<String>) {
        let mut q = self.0.lock().unwrap();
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
        let q = self.0.lock().unwrap();
        (q.iter().filter(|j| j.child.is_some()).count(), q.len())
    }
    pub(super) fn tick(&self, max_runtime: u64, retry_delay: u64) {
        let mut q = self.0.lock().unwrap();
        let mut active = q.iter().filter(|j| j.child.is_some()).count();
        q.retain_mut(|job| {
            if let Some(child) = job.child.as_mut() {
                if job.at.elapsed() >= Duration::from_millis(max_runtime) {
                    let _ = child.kill();
                }
                match child.try_wait() {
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
                    Err(_) => {
                        active -= 1;
                        job.child = None;
                        return false;
                    }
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
        let q = self.0.lock().unwrap();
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
}
impl Drop for Queue {
    fn drop(&mut self) {
        if let Ok(q) = self.0.get_mut() {
            for j in q {
                if let Some(child) = j.child.as_mut() {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            }
        }
    }
}
