//! An independent producer owns absolute deadlines; engine maintenance uses
//! the sole receiving worker and is visible to arrivals. Linux tmpfs control.
use fold_probe::Store;
use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    if args.len() != 5 {
        return Err(io::Error::other(
            "usage: open_load NEW_DIR keep|fold|rewrite N PERIOD_NS",
        ));
    }
    let n: u32 = args[3].parse().map_err(io::Error::other)?;
    let ns: u64 = args[4].parse().map_err(io::Error::other)?;
    if n == 0 || ns == 0 || !matches!(args[2].as_str(), "keep" | "fold" | "rewrite") {
        return Err(io::Error::other("positive N/period and known arm required"));
    }
    let period = Duration::from_nanos(ns);
    let path = Path::new(&args[1]);
    fs::create_dir(path)?;
    let db = Store::open(path, true)?;
    for lane in 0..3 {
        db.commit(
            lane,
            (lane..63)
                .step_by(3)
                .map(|i| {
                    (
                        (100 + i as u64).to_le_bytes().to_vec(),
                        Some(vec![i as u8; 4096]),
                    )
                })
                .collect(),
        )?;
    }

    let (tx, rx) = mpsc::channel();
    let base = Instant::now() + Duration::from_millis(15);
    let sender = thread::spawn(move || {
        let mut times = Vec::with_capacity(n as usize);
        for i in 0..n {
            let due = base + period * i;
            if let Some(left) = due.checked_duration_since(Instant::now()) {
                thread::sleep(left);
            }
            let begin = Instant::now();
            tx.send(i).unwrap();
            times.push((begin, Instant::now()));
        }
        times
    });
    let mut events = Vec::with_capacity(n as usize);
    for i in 0..n {
        assert_eq!(rx.recv().unwrap(), i);
        let lane = i as usize % 3;
        let changes = vec![(7u64.to_le_bytes().to_vec(), Some(vec![(i % 251) as u8; 32]))];
        let start = Instant::now();
        db.commit(lane, changes)?;
        let ack = Instant::now();
        let maintenance = if args[2] != "keep" && (i + 1) % 16 == 0 {
            let entered = Instant::now();
            db.fold_mode(args[2] == "fold")?;
            Some((entered, Instant::now()))
        } else {
            None
        };
        events.push((start, ack, maintenance));
    }
    let sent = sender.join().unwrap();
    drop(db);
    let db = Store::open(path, false)?;
    for i in 0..63_u64 {
        assert_eq!(db.get(&(100 + i).to_le_bytes())?, Some(vec![i as u8; 4096]));
    }
    assert_eq!(
        db.get(&7u64.to_le_bytes())?,
        Some(vec![((n - 1) % 251) as u8; 32])
    );
    let offset = |v: Instant| v.duration_since(base).as_nanos();
    let out = io::stdout();
    let mut out = io::BufWriter::new(out.lock());
    writeln!(
        out,
        "id,due_ns,send_begin_ns,send_return_ns,api_start_ns,ack_ns,maint_start_ns,maint_end_ns"
    )?;
    for (i, ((lo, hi), (start, ack, maintenance))) in sent.into_iter().zip(events).enumerate() {
        let (m0, m1) = maintenance.map_or((0, 0), |(a, b)| (offset(a), offset(b)));
        writeln!(
            out,
            "{i},{},{},{},{},{},{m0},{m1}",
            i as u64 * ns,
            offset(lo),
            offset(hi),
            offset(start),
            offset(ack)
        )?;
    }
    out.flush()
}
