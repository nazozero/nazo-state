use crate::config::{Config, Data, Work};
use crate::engines::{Backend, Server, Worker};
use crate::resources;
use crate::resp::{Client, Reply};
use crate::{Result, cpu_ns};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn db_stats(addr: &str) -> Result<Value> {
    fn read_value(r: &mut impl BufRead) -> Result<Value> {
        let mut line = String::new();
        r.read_line(&mut line).map_err(err)?;
        let line = line.strip_suffix("\r\n").ok_or("missing RESP line")?;
        let body = line.get(1..).ok_or("empty RESP line")?;
        match line.as_bytes()[0] {
            b'*' => {
                let count: usize = body.parse().map_err(err)?;
                (0..count).map(|_| read_value(r)).collect::<Result<Vec<_>>>().map(Value::Array)
            }
            b':' => Ok(json!(body.parse::<i64>().map_err(err)?)),
            b'$' => {
                let len: usize = body.parse().map_err(err)?;
                let mut value = vec![0; len + 2];
                r.read_exact(&mut value).map_err(err)?;
                if &value[len..] != b"\r\n" {
                    return Err("invalid RESP bulk terminator".into());
                }
                Ok(json!(std::str::from_utf8(&value[..len]).map_err(err)?))
            }
            b'+' => Ok(json!(body)),
            _ => Err(format!("unexpected MEMORY STATS reply: {line}")),
        }
    }

    let mut conn = TcpStream::connect(addr).map_err(err)?;
    conn.set_read_timeout(Some(Duration::from_secs(15))).map_err(err)?;
    conn.write_all(b"*2\r\n$6\r\nMEMORY\r\n$5\r\nSTATS\r\n").map_err(err)?;
    let result = read_value(&mut BufReader::new(conn))?;
    let raw = result.as_array().ok_or("MEMORY STATS array required")?;
    let mut selected = serde_json::Map::new();
    for kv in raw.chunks_exact(2) {
        let key = kv[0].as_str().ok_or("MEMORY STATS key required")?;
        if key == "db.0" {
            for f in kv[1].as_array().ok_or("MEMORY STATS db.0 array")?.chunks_exact(2) {
                let name = f[0].as_str().ok_or("MEMORY STATS db.0 key")?;
                if name.starts_with("overhead.hashtable.") {
                    selected.insert(format!("db.0.{name}"), f[1].clone());
                }
            }
        } else if key.starts_with("db.dict.") || matches!(key, "keys.count" | "dataset.bytes" | "overhead.total" | "total.allocated") {
            selected.insert(key.into(), kv[1].clone());
        }
    }
    Ok(Value::Object(selected))
}

struct Report<'a> {
    c: &'a Config,
    data: &'a Data,
    ticks: f64,
    started: Instant,
    phases: Vec<Value>,
    work: Vec<Value>,
}

impl Report<'_> {
    fn snapshot(&mut self, b: &Server, name: &str, first_live: usize) -> Result<()> {
        let started = Instant::now();
        let pid = b.pid().ok_or("no owned server pid")?;
        let client = resources::usage(std::process::id(), self.ticks);
        let server = resources::usage(pid, self.ticks);
        let client_cpu_ns = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
        let snapshot_span_ns = started.elapsed().as_nanos() as u64;
        let live = self.data.keys.len() - first_live;
        let mut admin = Client::connect(b.lifecycle_address()).map_err(err)?;
        let mut info = serde_json::Map::new();
        let mut stats = Value::Null;
        let candidate = self.c.engine == "nazo-wire";
        if !candidate {
            if admin.execute(&[b"DBSIZE"]).map_err(err)? != Reply::Integer(live as i64) {
                return Err(format!("{name} expected DBSIZE {live}"));
            }
            let Reply::Bulk(fields) = admin.execute(&[b"INFO", b"MEMORY"]).map_err(err)? else {
                return Err("INFO MEMORY bulk required".into());
            };
            let fields = std::str::from_utf8(fields).map_err(err)?;
            for name in ["used_memory", "used_memory_rss", "used_memory_peak", "used_memory_dataset", "used_memory_overhead",
                         "allocator_allocated", "allocator_active", "allocator_resident", "allocator_muzzy",
                         "mem_overhead_db_hashtable_rehashing", "lazyfree_pending_objects", "active_defrag_running"] {
                if let Some(value) = fields.lines().filter_map(|line| line.split_once(':'))
                    .find_map(|(k,v)| (k == name).then_some(v)) {
                    info.insert(name.into(), json!(value.trim().parse::<u64>().map_err(err)?));
                }
            }
            stats = db_stats(b.lifecycle_address())?;
        }
        let n = self.data.keys.len();
        let mut samples = (0..16).map(|i| i * (n - 1) / 15).collect::<Vec<_>>();
        samples.extend([first_live.saturating_sub(1).min(n-1), first_live.min(n-1)]);
        samples.sort_unstable();
        samples.dedup();
        for i in &samples {
            let reply = admin.execute(&[b"GET", &self.data.keys[*i]]).map_err(err)?;
            let expected = if *i < first_live { Reply::Nil } else { Reply::Bulk(self.data.value(*i, 0)) };
            if reply != expected {
                return Err(format!("{name} response mismatch at key {i}"));
            }
        }
        let total = json!({"rss_kib":client.rss_kib.ok_or("client RSS")? + server.rss_kib.ok_or("server RSS")?,
            "pss_kib":client.pss_kib.ok_or("client PSS")? + server.pss_kib.ok_or("server PSS")?});
        self.phases.push(json!({"stage":name,"expected_live":live,"dbsize":(!candidate).then_some(live),
            "sampled_keys":samples.len(),"client":client,"server":server,"total":total,
            "since_start_ns":self.started.elapsed().as_nanos() as u64,
            "sample_wall_ns":snapshot_span_ns,"probe_wall_ns":started.elapsed().as_nanos() as u64-snapshot_span_ns,
            "client_cpu_ns":client_cpu_ns,"info_memory":info,"memory_stats":stats}));
        Ok(())
    }

    fn refill(&mut self, b: &Server, name: &str) -> Result<()> {
        let mut client = Client::connect(b.lifecycle_address()).map_err(err)?;
        let (c, data) = (self.c, self.data);
        self.account(b, name, data.keys.len(), || b.populate(c, data, &mut client))
    }

    fn account<T>(&mut self, b: &Server, name: &str, commands: usize, f: impl FnOnce() -> Result<T>) -> Result<T> {
        let pid = b.pid().ok_or("no owned server pid")?;
        let before = resources::usage(pid, self.ticks).cpu_seconds.ok_or("server cpu")?;
        let cpu = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
        let at = Instant::now();
        let result = f()?;
        let wall_ns = at.elapsed().as_nanos() as u64;
        let client_cpu_ns = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID) - cpu;
        let after = resources::usage(pid, self.ticks).cpu_seconds.ok_or("server cpu")?;
        self.work.push(json!({"phase":name,"commands":commands,"wall_ns":wall_ns,
            "server_cpu_ns":((after-before)*1e9).round() as u64,"client_cpu_ns":client_cpu_ns}));
        Ok(result)
    }

    fn deletes(&mut self, b: &Server, warm: bool) -> Result<()> {
        let c = self.c;
        let data = self.data;
        let width = c.threads;
        std::thread::scope(|threads| -> Result<()> {
            let mut requests = Vec::new();
            let (finished, completed) = mpsc::channel::<Result<()>>();
            for index in 0..width {
                let mut worker = b.worker(c)?;
                let (send, recv) = mpsc::channel::<(usize, usize)>();
                requests.push(send);
                let reply = finished.clone();
                threads.spawn(move || {
                    while let Ok((from, to)) = recv.recv() {
                        let result = (from..to).try_for_each(|i| {
                            let answer = worker.apply(data, index + width*i, true, 1, false, c)?;
                            if answer != 2 {
                                return Err("expected two successful deletions".into());
                            }
                            Ok(())
                        });
                        if reply.send(result).is_err() {
                            break;
                        }
                    }
                });
            }
            drop(finished);
            let execute = |from, to| {
                for sender in &requests {
                    sender.send((from,to)).map_err(err)?;
                }
                for _ in 0..width {
                    completed.recv().map_err(err)??;
                }
                Ok(())
            };
            let warm_count = c.fixed_warmup_batches;
            if warm {
                self.account(b, "warmup_del", width*warm_count, || execute(0,warm_count))?;
            } else {
                let head = warm_count + c.fixed_batches/2;
                let tail = warm_count + c.fixed_batches;
                self.account(b, "measured_del_first_half", width*(head-warm_count), || execute(warm_count,head))?;
                self.snapshot(b, "half_deleted", head*width*2)?;
                self.account(b, "measured_del_second_half", width*(tail-head), || execute(head,tail))?;
            }
            Ok(())
        })
    }
}

fn exact(b: &Server, data: &Data, empty: bool) -> Result<()> {
    let mut conn = Client::connect(b.lifecycle_address()).map_err(err)?;
    let indices = (0..data.keys.len()).collect::<Vec<_>>();
    for group in indices.chunks(256) {
        conn.send_data(data, group, false, 0, None, false).map_err(err)?;
        for i in group {
            let got = conn.read_reply().map_err(err)?;
            let want = if empty { Reply::Nil } else { Reply::Bulk(data.value(*i, 0)) };
            if got != want {
                return Err(format!("full oracle mismatch at {i}"));
            }
        }
    }
    Ok(())
}

fn child_cpu_ns() -> u64 {
    let mut r: libc::rusage = unsafe { std::mem::zeroed() };
    assert_eq!(unsafe { libc::getrusage(libc::RUSAGE_CHILDREN, &mut r) }, 0);
    let micros = |t: libc::timeval| (t.tv_sec as u64)*1_000_000 + t.tv_usec as u64;
    1_000*(micros(r.ru_utime) + micros(r.ru_stime))
}

pub fn run(c: &Config, data: &Data, path: &Path, ticks: f64) -> Result<Value> {
    if c.wire_del != 2 || c.workload != Work::Write || c.mode != "memory" || c.threads != 4
        || c.fixed_batches != 25000 || c.fixed_warmup_batches != 1024 || data.keys.len() != 208192 || c.payload != 64 {
        return Err("unregistered lifecycle dimensions".into());
    }
    let child_before = child_cpu_ns();
    let mut report = Report { c, data, ticks, started: Instant::now(), phases: Vec::new(), work: Vec::new() };
    let mut b = Server::open(c, data, path, false)?;
    let n = data.keys.len();
    report.snapshot(&b, "startup", n)?;
    report.refill(&b, "prefill_set")?;
    report.snapshot(&b, "prefilled", 0)?;
    report.deletes(&b, true)?;
    report.snapshot(&b, "after_warmup", 8192)?;
    report.deletes(&b, false)?;
    report.snapshot(&b, "deleted_end", n)?;
    let idle = Instant::now();
    std::thread::sleep(Duration::from_secs(1));
    report.snapshot(&b, "idle_1s", n)?;
    std::thread::sleep(Duration::from_secs(12).saturating_sub(idle.elapsed()));
    report.snapshot(&b, "idle_12s", n)?;
    report.account(&b, "all_nil_oracle", n, || exact(&b, data, true))?;
    report.refill(&b, "reuse_set")?;
    report.snapshot(&b, "refilled_same_keys", 0)?;
    report.account(&b, "all_exact_reuse_oracle", n, || exact(&b, data, false))?;
    report.snapshot(&b, "pre_shutdown", 0)?;
    let effective = b.configuration();
    let pid = b.pid().ok_or("missing server ref")?;
    let stop_at = Instant::now();
    let status = b.signal_stop()?;
    let shutdown = json!({"seconds":stop_at.elapsed().as_secs_f64(),"signal":status.signal(),"exit_code":status.code(),
        "proc_exited":!Path::new(&format!("/proc/{pid}")).exists(),
        "server_lifecycle_cpu_ns":child_cpu_ns()-child_before});
    if status.code() != Some(0) && status.signal() != Some(libc::SIGTERM) {
        return Err(format!("unexpected server exit {status}"));
    }
    Ok(json!({"stages":report.phases,"work":report.work,"shutdown":shutdown,"verified_all_nil":n,
        "verified_all_exact_after_refill":n,"effective_configuration":effective}))
}
