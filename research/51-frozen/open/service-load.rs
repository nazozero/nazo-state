use hdrhistogram::Histogram;
use serde_json::json;
use std::fs;
use std::hint::spin_loop;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Barrier, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const KEYS: usize = 8192;
const QUEUE: usize = 8192;

struct Wire {
    stream: BufReader<TcpStream>,
    out: Vec<u8>,
    scratch: Vec<u8>,
}

impl Wire {
    fn connect(addr: &str) -> io::Result<Self> {
        let s = TcpStream::connect(addr)?;
        s.set_nodelay(true)?;
        s.set_read_timeout(Some(Duration::from_secs(8)))?;
        s.set_write_timeout(Some(Duration::from_secs(8)))?;
        Ok(Self {
            stream: BufReader::with_capacity(65536, s),
            out: Vec::new(),
            scratch: Vec::new(),
        })
    }

    fn append(&mut self, args: &[&[u8]]) {
        write!(self.out, "*{}\r\n", args.len()).unwrap();
        for arg in args {
            self.out.push(b'$');
            write!(self.out, "{}\r\n", arg.len()).unwrap();
            self.out.extend_from_slice(arg);
            self.out.extend_from_slice(b"\r\n");
        }
    }

    fn send(&mut self) -> io::Result<()> {
        self.stream.get_mut().write_all(&self.out)?;
        self.out.clear();
        Ok(())
    }

    fn ok(&mut self) -> io::Result<()> {
        let mut response = [0; 5];
        self.stream.read_exact(&mut response)?;
        if &response != b"+OK\r\n" {
            return Err(io::Error::other(format!(
                "unexpected SET reply {response:?}"
            )));
        }
        Ok(())
    }

    fn value(&mut self, expected: &[u8]) -> io::Result<()> {
        self.scratch.clear();
        self.stream.read_until(b'\n', &mut self.scratch)?;
        let got = self
            .scratch
            .strip_prefix(b"$")
            .and_then(|p| p.strip_suffix(b"\r\n"))
            .and_then(|p| std::str::from_utf8(p).ok())
            .and_then(|s| s.parse::<usize>().ok());
        if got != Some(expected.len()) {
            return Err(io::Error::other(format!("invalid GET length {got:?}")));
        }
        self.scratch.resize(expected.len() + 2, 0);
        self.stream.read_exact(&mut self.scratch)?;
        if &self.scratch[..expected.len()] != expected || &self.scratch[expected.len()..] != b"\r\n"
        {
            return Err(io::Error::other("unexpected GET value"));
        }
        Ok(())
    }
}

fn key(index: usize) -> ([u8; 32], usize) {
    let mut bytes = [0x5c; 32];
    bytes[..8].copy_from_slice(&(index as u64).to_le_bytes());
    (bytes, 8 + index % 25)
}

fn fill(value: &mut [u8], index: usize, version: u8) {
    value[0] = version;
    value[1..9].copy_from_slice(&(index as u64).to_le_bytes());
}

fn pin(cpu: usize) {
    let mut set = unsafe { std::mem::zeroed::<libc::cpu_set_t>() };
    unsafe { libc::CPU_SET(cpu, &mut set) };
    let rc = unsafe { libc::sched_setaffinity(0, std::mem::size_of_val(&set), &set) };
    assert_eq!(rc, 0, "{}", io::Error::last_os_error());
}

fn cpu_ns(clock: libc::clockid_t) -> u64 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    assert_eq!(unsafe { libc::clock_gettime(clock, &mut t) }, 0);
    t.tv_sec as u64 * 1_000_000_000 + t.tv_nsec as u64
}

fn proc_ticks(pid: u32) -> u64 {
    let text = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let tail = text.rsplit_once(')').unwrap().1;
    tail.split_whitespace()
        .skip(11)
        .take(2)
        .map(|s| s.parse::<u64>().unwrap())
        .sum()
}

fn ns(d: Duration) -> u64 {
    d.as_nanos() as u64
}

fn mix(mut x: usize) -> usize {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[derive(Copy, Clone)]
enum Case {
    Read,
    Mix,
    Pipe,
}

#[derive(Copy, Clone)]
struct Job {
    index: usize,
    due: Instant,
    enqueued: Instant,
}

struct Record {
    hist: [[Histogram<u64>; 5]; 2],
    role_cutoff: [usize; 2],
    versions: Vec<u8>,
    before_cutoff: usize,
    total: usize,
    last: Instant,
}

fn worker(
    mut wire: Wire,
    other: mpsc::Receiver<Job>,
    cfg: &Config,
    id: usize,
    cutoff: Instant,
) -> io::Result<Record> {
    let mut record = Record {
        hist: std::array::from_fn(|_| std::array::from_fn(|_| Histogram::new(3).unwrap())),
        role_cutoff: [0; 2],
        versions: vec![0; KEYS / cfg.cpus.len()],
        before_cutoff: 0,
        total: 0,
        last: cutoff,
    };
    let mut value = vec![0x6d; cfg.len];
    let width = if matches!(cfg.case, Case::Pipe) { 4 } else { 1 };
    for job in other {
        let pop = Instant::now();
        let mut indexes = [0usize; 4];
        let writing = matches!(cfg.case, Case::Mix) && mix(job.index ^ 0x815) % 5 == 0;
        for (i, slot) in indexes[..width].iter_mut().enumerate() {
            *slot = mix(job.index.wrapping_add(i.wrapping_mul(0x77b3)) ^ cfg.seed)
                % record.versions.len();
            let index = *slot * cfg.cpus.len() + id;
            let (buf, n) = key(index);
            if writing {
                record.versions[*slot] ^= 1;
                fill(&mut value, index, record.versions[*slot]);
                wire.append(&[b"SET", &buf[..n], &value]);
            } else {
                wire.append(&[b"GET", &buf[..n]]);
            }
        }
        let sent = Instant::now();
        wire.send()?;
        if writing {
            wire.ok()?;
        } else {
            for &slot in &indexes[..width] {
                fill(
                    &mut value,
                    slot * cfg.cpus.len() + id,
                    record.versions[slot],
                );
                wire.value(&value)?;
            }
        }
        let done = Instant::now();
        for (hist, sample) in record.hist[usize::from(writing)].iter_mut().zip([
            job.enqueued - job.due,
            pop - job.enqueued,
            sent - pop,
            done - sent,
            done - job.due,
        ]) {
            hist.record(ns(sample).max(1)).unwrap();
        }
        record.total += 1;
        record.before_cutoff += usize::from(done <= cutoff);
        record.role_cutoff[usize::from(writing)] += usize::from(done <= cutoff);
        record.last = done;
    }
    Ok(record)
}

struct Config {
    addr: String,
    pid: u32,
    case: Case,
    len: usize,
    rate: usize,
    ms: u64,
    producer: usize,
    cpus: Vec<usize>,
    seed: usize,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    assert_eq!(
        argv.len(),
        9,
        "ADDRESS PID read|mix|pipe BYTES RATE MS PRODUCER CPUS SEED"
    );
    let cfg = Config {
        addr: argv[0].clone(),
        pid: argv[1].parse()?,
        case: match argv[2].as_str() {
            "read" => Case::Read,
            "mix" => Case::Mix,
            "pipe" => Case::Pipe,
            _ => return Err("unknown work".into()),
        },
        len: argv[3].parse()?,
        rate: argv[4].parse()?,
        ms: argv[5].parse()?,
        producer: argv[6].parse()?,
        cpus: argv[7]
            .split(',')
            .map(str::parse)
            .collect::<Result<_, _>>()?,
        seed: argv[8].parse()?,
    };
    assert!(cfg.len >= 9 && cfg.rate > 0 && cfg.ms > 0 && !cfg.cpus.is_empty());
    assert_eq!(KEYS % cfg.cpus.len(), 0);
    pin(cfg.producer);
    let mut control = Wire::connect(&cfg.addr)?;
    let mut value = vec![0x6d; cfg.len];
    for index in 0..KEYS {
        let (buf, n) = key(index);
        fill(&mut value, index, 0);
        control.append(&[b"SET", &buf[..n], &value]);
        control.send()?;
        control.ok()?;
    }
    let offered = cfg.rate * cfg.ms as usize / 1000;
    let ready = Arc::new(Barrier::new(cfg.cpus.len() + 1));
    let epoch = OnceLock::new();
    let (used_cpu, producer_cpu, server_ticks, records, dropped, cutoff, start) =
        thread::scope(|scope| -> io::Result<_> {
            let mut handles = Vec::new();
            let mut senders = Vec::new();
            for (id, &cpu) in cfg.cpus.iter().enumerate() {
                let wire = Wire::connect(&cfg.addr)?;
                let (send, receive) = mpsc::sync_channel(QUEUE);
                senders.push(send);
                let barrier = ready.clone();
                let time = &epoch;
                let config = &cfg;
                handles.push(scope.spawn(move || {
                    pin(cpu);
                    barrier.wait();
                    let cutoff = *time.get().unwrap() + Duration::from_millis(config.ms);
                    worker(wire, receive, config, id, cutoff)
                }));
            }
            let start = Instant::now() + Duration::from_millis(20);
            epoch.set(start).unwrap();
            let cutoff = start + Duration::from_millis(cfg.ms);
            ready.wait();
            thread::sleep(start.saturating_duration_since(Instant::now()));
            let c0 = cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID);
            let s0 = proc_ticks(cfg.pid);
            let p0 = cpu_ns(libc::CLOCK_THREAD_CPUTIME_ID);
            let mut dropped = 0;
            for index in 0..offered {
                let due =
                    start + Duration::from_nanos(index as u64 * 1_000_000_000 / cfg.rate as u64);
                while Instant::now() < due {
                    spin_loop();
                }
                let msg = Job {
                    index,
                    due,
                    enqueued: Instant::now(),
                };
                match senders[index % senders.len()].try_send(msg) {
                    Ok(()) => {}
                    Err(mpsc::TrySendError::Full(_)) => dropped += 1,
                    Err(mpsc::TrySendError::Disconnected(_)) => {
                        return Err(io::Error::other("load worker exited"));
                    }
                }
            }
            let producer_cpu = cpu_ns(libc::CLOCK_THREAD_CPUTIME_ID) - p0;
            drop(senders);
            let records: Vec<Record> = handles
                .into_iter()
                .map(|h| h.join().map_err(|_| io::Error::other("worker panic"))?)
                .collect::<Result<_, _>>()?;
            Ok((
                cpu_ns(libc::CLOCK_PROCESS_CPUTIME_ID) - c0,
                producer_cpu,
                proc_ticks(cfg.pid) - s0,
                records,
                dropped,
                cutoff,
                start,
            ))
        })?;
    let elapsed = ns(records.iter().map(|r| r.last).max().unwrap().max(cutoff) - start);
    let completed: usize = records.iter().map(|r| r.total).sum();
    let before_cutoff: usize = records.iter().map(|r| r.before_cutoff).sum();
    assert_eq!(offered, completed + dropped);
    let mut all: [Histogram<u64>; 5] = std::array::from_fn(|_| Histogram::new(3).unwrap());
    let mut roles: [[Histogram<u64>; 5]; 2] =
        std::array::from_fn(|_| std::array::from_fn(|_| Histogram::new(3).unwrap()));
    let mut role_cutoff = [0usize; 2];
    for (id, record) in records.into_iter().enumerate() {
        for role in 0..2 {
            for (dst, src) in roles[role].iter_mut().zip(&record.hist[role]) {
                dst.add(src)?;
            }
            role_cutoff[role] += record.role_cutoff[role];
        }
        for (slot, &version) in record.versions.iter().enumerate() {
            let index = slot * cfg.cpus.len() + id;
            let (buf, n) = key(index);
            fill(&mut value, index, version);
            control.append(&[b"GET", &buf[..n]]);
            control.send()?;
            control.value(&value)?;
        }
    }
    for role in &roles {
        for (dst, src) in all.iter_mut().zip(role) {
            dst.add(src)?;
        }
    }
    let report = |hs: &[Histogram<u64>; 5]| -> Vec<_> {
        hs.iter().map(|h| json!({
        "count": h.len(), "p95": h.value_at_quantile(0.95), "p99": h.value_at_quantile(0.99),
        "p999": (h.len() >= 100000).then(|| h.value_at_quantile(0.999))
        ,"bins": h.iter_recorded().map(|b| [b.value_iterated_to(), b.count_at_value()]).collect::<Vec<_>>()
    })).collect()
    };
    let nwrites = (0..offered)
        .filter(|i| matches!(cfg.case, Case::Mix) && mix(i ^ 0x815) % 5 == 0)
        .count();
    let stats = report(&all);
    let per_batch = if matches!(cfg.case, Case::Pipe) { 4 } else { 1 };
    println!(
        "{}",
        json!({
            "ordered_stages": ["producer_lateness", "user_fifo", "encode", "tcp_request_wall", "due_to_reply"],
            "latency_ns": stats, "roles":{"read":report(&roles[0]), "write":report(&roles[1])}, "role_offered":[offered-nwrites,nwrites], "role_cutoff":role_cutoff, "producer_cpu_ns":producer_cpu, "offered": offered, "completed": completed, "before_cutoff": before_cutoff,
            "dropped": dropped, "wall_ns": elapsed, "client_cpu_ns": used_cpu, "server_ticks": server_ticks,
            "commands_per_job":per_batch, "oracle_keys":KEYS, "errors":0
        })
    );
    Ok(())
}
