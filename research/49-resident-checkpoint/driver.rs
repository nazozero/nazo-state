use nazo_state::{Change, DurableStore};
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

type Db = DurableStore<u64, Vec<u8>>;
#[repr(C)]
struct Timespec {
    sec: std::ffi::c_long,
    nsec: std::ffi::c_long,
}
unsafe extern "C" {
    fn clock_gettime(id: i32, out: *mut Timespec) -> i32;
}
fn cpu() -> u64 {
    let mut t = Timespec { sec: 0, nsec: 0 };
    assert_eq!(unsafe { clock_gettime(2, &mut t) }, 0);
    t.sec as u64 * 1_000_000_000 + t.nsec as u64
}

struct Row {
    start: Instant,
    phase: &'static str,
    index: usize,
    wall: u64,
    cpu: u64,
    len: u64,
    alloc: u64,
}
fn phase<T>(
    dir: &Path,
    name: &'static str,
    index: usize,
    run: impl FnOnce() -> io::Result<T>,
) -> io::Result<(T, Row)> {
    if std::env::var_os("TRACE49").is_some() {
        eprintln!("phase {name}");
    }
    let c = cpu();
    let start = Instant::now();
    let result = run()?;
    let wall = start.elapsed().as_nanos() as u64;
    let cost = cpu() - c;
    let wal = fs::metadata(dir.join("state.wal"))?;
    Ok((
        result,
        Row {
            start,
            phase: name,
            index,
            wall,
            cpu: cost,
            len: wal.len(),
            alloc: wal.blocks() * 512,
        },
    ))
}

fn shape(case: &str) -> (usize, usize) {
    match case {
        "small" | "mixed" | "read-only" => (32_768, 32),
        "boundary" => (16_384, 0),
        "large" => (512, 4096),
        "ttl" => (8192, 32),
        _ => panic!("unknown case"),
    }
}

fn seed(db: &Db, case: &str, n: usize, size: usize) -> io::Result<()> {
    let future = Instant::now() + Duration::from_secs(3600);
    for offset in (0..n).step_by(64) {
        let keys: [u64; 64] = std::array::from_fn(|j| 100 + (offset + j) as u64);
        db.transaction(keys, |_| {
            (
                std::array::from_fn(|j| {
                    let value = vec![((offset + j) % 251) as u8; size];
                    if case == "ttl" && j % 4 == 0 {
                        Change::until(value, future)
                    } else {
                        Change::set(value)
                    }
                }),
                (),
            )
        })?;
    }
    if case == "ttl" {
        let keys: [u64; 64] = std::array::from_fn(|j| 100 + n as u64 + j as u64);
        let end = Instant::now() + Duration::from_millis(50);
        db.transaction(keys, |_| {
            (
                std::array::from_fn(|_| Change::until(vec![1; size], end)),
                (),
            )
        })?;
        thread::sleep(end.saturating_duration_since(Instant::now()) + Duration::from_millis(2));
    }
    db.insert(7, vec![0; 32])?;
    Ok(())
}

fn until(instant: Instant) {
    let remaining = instant.saturating_duration_since(Instant::now());
    if !remaining.is_zero() {
        thread::sleep(remaining);
    }
}

#[derive(Copy, Clone)]
struct Event {
    op: &'static str,
    planned: u64,
    sent: u64,
    begin: u64,
    end: u64,
}
fn ns(start: Instant) -> u64 {
    start.elapsed().as_nanos() as u64
}

fn open_load(
    dir: &Path,
    db: &Arc<Db>,
    case: &str,
    n: usize,
    output: &Path,
    rows: &mut Vec<Row>,
) -> io::Result<u8> {
    const OPS: usize = 8192;
    const GAP: u64 = 125_000;
    let epoch = Instant::now() + Duration::from_millis(30);
    let mut workers = Vec::new();
    let mut lanes = Vec::new();
    for _ in 0..4 {
        let (tx, rx) = mpsc::channel::<(usize, u64, bool)>();
        lanes.push(tx);
        let db = Arc::clone(db);
        workers.push(thread::spawn(move || -> io::Result<Vec<Event>> {
            let mut events = Vec::with_capacity(OPS / 4);
            for (i, sent, write) in rx {
                let begin = ns(epoch);
                if write {
                    db.insert(7, vec![(i % 251) as u8; 32])?;
                } else {
                    let k = (i * 8191) % n;
                    let ok = db.read(&(100 + k as u64), |value| {
                        value.is_some_and(|v| v.first() == Some(&((k % 251) as u8)))
                    })?;
                    assert!(ok);
                }
                events.push(Event {
                    op: if write { "write" } else { "read" },
                    planned: i as u64 * GAP,
                    sent,
                    begin,
                    end: ns(epoch),
                });
            }
            Ok(events)
        }));
    }
    let cp_db = Arc::clone(db);
    let cp_dir = dir.to_owned();
    let maintenance = thread::spawn(move || -> io::Result<Vec<(u64, u64, Row)>> {
        let mut spans = Vec::new();
        for j in 0..8 {
            until(epoch + Duration::from_millis(80 + j as u64 * 120));
            let (_, row) = phase(&cp_dir, "checkpoint", j, || cp_db.checkpoint())?;
            let start = row.start.duration_since(epoch).as_nanos() as u64;
            spans.push((start, start + row.wall, row));
        }
        Ok(spans)
    });
    let mut last = 0;
    for i in 0..OPS {
        until(epoch + Duration::from_nanos(i as u64 * GAP));
        let write = case == "mixed" && i % 16 == 3;
        if write {
            last = (i % 251) as u8;
        }
        lanes[i % 4]
            .send((i, ns(epoch), write))
            .expect("worker stopped");
    }
    drop(lanes);
    let mut all = Vec::with_capacity(OPS);
    for w in workers {
        all.extend(w.join().expect("worker panic")?);
    }
    let spans = maintenance.join().expect("maintenance panic")?;
    // Indexed by the scheduled operation. Little-endian nanoseconds from epoch.
    let mut raw = vec![[0u64; 3]; OPS];
    for e in &all {
        raw[(e.planned / GAP) as usize] = [e.sent, e.begin, e.end];
    }
    let mut events = BufWriter::new(File::create(output.with_extension("events"))?);
    for entry in raw {
        for stamp in entry {
            events.write_all(&stamp.to_le_bytes())?;
        }
    }
    events.flush()?;
    let mut cuts = BufWriter::new(File::create(output.with_extension("spans.csv"))?);
    writeln!(cuts, "checkpoint,start_ns,end_ns")?;
    for (a, b, r) in &spans {
        writeln!(cuts, "{},{},{}", r.index, a, b)?;
    }
    let mut stats = BufWriter::new(File::create(output.with_extension("tails.csv"))?);
    writeln!(
        stats,
        "cohort,op,metric,count,p50_ns,p95_ns,p99_ns,p999_ns,max_ns"
    )?;
    let during = |e: &Event| spans.iter().any(|(a, b, _)| e.sent >= *a && e.sent < *b);
    for cohort in ["all", "sent_during_checkpoint"] {
        for op in ["all", "read", "write"] {
            let ev: Vec<_> = all
                .iter()
                .filter(|e| (op == "all" || e.op == op) && (cohort == "all" || during(e)))
                .collect();
            if ev.is_empty() {
                continue;
            }
            for metric in ["response", "sender_lag", "queue", "api"] {
                let mut times: Vec<_> = ev
                    .iter()
                    .map(|e| match metric {
                        "response" => e.end - e.planned,
                        "sender_lag" => e.sent - e.planned,
                        "queue" => e.begin - e.sent,
                        _ => e.end - e.begin,
                    })
                    .collect();
                times.sort_unstable();
                let at = |p: usize| times[(times.len() * p).div_ceil(1000) - 1];
                writeln!(
                    stats,
                    "{cohort},{op},{metric},{},{},{},{},{},{}",
                    times.len(),
                    at(500),
                    at(950),
                    at(990),
                    at(999),
                    at(1000)
                )?;
            }
        }
    }
    let mut meta = BufWriter::new(File::create(output.with_extension("window.csv"))?);
    writeln!(
        meta,
        "completed,first_due_ns,last_due_ns,last_response_end_ns"
    )?;
    writeln!(
        meta,
        "{},0,{},{}",
        all.len(),
        (OPS - 1) as u64 * GAP,
        all.iter().map(|e| e.end).max().unwrap()
    )?;
    rows.extend(spans.into_iter().map(|(_, _, row)| row));
    Ok(last)
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    let dir = PathBuf::from(&args[1]);
    let case = args[2].to_str().unwrap();
    let output = PathBuf::from(&args[3]);
    let (n, size) = shape(case);
    let open = || Db::open_with_shards(&dir, 64);
    let (db, r) = phase(&dir, "init", 0, open)?;
    let db = Arc::new(db);
    let mut rows = vec![r];
    rows.push(phase(&dir, "seed", 0, || seed(&db, case, n, size))?.1);
    let last = if matches!(case, "read-only" | "mixed") {
        let (last, row) = phase(&dir, "open_window", 0, || {
            open_load(&dir, &db, case, n, &output, &mut rows)
        })?;
        rows.push(row);
        last
    } else {
        for pass in 0..4 {
            rows.push(phase(&dir, "hot", pass, || db.insert(7, vec![pass as u8; 32]))?.1);
            rows.push(phase(&dir, "checkpoint", pass, || db.checkpoint())?.1);
        }
        3
    };
    drop(db);
    let (db, row) = phase(&dir, "reopen", 0, open)?;
    rows.push(row);
    rows.push(
        phase(&dir, "verify", 0, || {
            assert_eq!(db.resident_len()?, n + 1);
            for k in 0..n {
                assert!(db.read(&(100 + k as u64), |v| v.is_some_and(
                    |b| b.len() == size && b.iter().all(|&x| x == (k % 251) as u8)
                ))?);
            }
            assert!(db.read(&7, |v| v.is_some_and(|v| v == &[last; 32]))?);
            if case == "ttl" {
                for j in 0..64 {
                    assert!(db.read(&(100 + (n + j) as u64), |v| v.is_none())?);
                }
            }
            Ok(())
        })?
        .1,
    );
    drop(db);
    let mut file = BufWriter::new(File::create(output)?);
    writeln!(file, "phase,index,wall_ns,cpu_ns,wal_bytes,wal_alloc_bytes")?;
    for r in rows {
        writeln!(
            file,
            "{},{},{},{},{},{}",
            r.phase, r.index, r.wall, r.cpu, r.len, r.alloc
        )?;
    }
    Ok(())
}
