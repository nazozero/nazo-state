use nazo_state::WriteStore;
use std::{env, fs, sync::mpsc, thread, time::{Duration, Instant}};

const ROWS: u64 = 131_072;

fn metric(path: &str, field: &str) -> u64 {
    let text = fs::read_to_string(path).unwrap();
    let line = if field.is_empty() { text.as_str() } else {
        text.lines().find_map(|line| line.strip_prefix(field)).unwrap()
    };
    line.split_whitespace().next().unwrap().parse().unwrap()
}

fn cadence(shape: &str) -> Option<usize> {
    match shape {
        "permanent" => None,
        "sparse" => Some(4096),
        "dense" => Some(1),
        "stale" => Some(64),
        _ => panic!("unknown shape"),
    }
}

fn seed(db: &WriteStore, shape: &str) {
    for start in (0..ROWS).step_by(64) {
        let rows = (start..start + 64)
            .map(|k| (k.to_le_bytes().to_vec(), (k * 19).to_le_bytes().to_vec()))
            .collect();
        db.replace_many_owned(rows).unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(24 * 3600);
    if let Some(step) = cadence(shape) {
        for k in (0..ROWS).step_by(step) {
            db.put(&k.to_le_bytes(), &(k * 19).to_le_bytes(), Some(deadline)).unwrap();
        }
    }
    db.sync().unwrap();
}

fn verify(db: &WriteStore, shape: &str) {
    assert_eq!(db.resident_len().unwrap() as u64, ROWS + 1);
    for k in 0..ROWS {
        db.read(&k.to_le_bytes(), |v| assert_eq!(v, Some(&(k * 19).to_le_bytes()[..]))).unwrap();
        let expires = shape != "stale" && cadence(shape).is_some_and(|step| k % step as u64 == 0);
        let ttl = db.ttl(&k.to_le_bytes()).unwrap().unwrap();
        assert_eq!(ttl.is_some(), expires);
        if let Some(ttl) = ttl {
            assert!((23 * 3600..=24 * 3600 + 60).contains(&ttl.as_secs()));
        }
    }
    db.read(b"writer", |v| assert_eq!(v, Some(&b"published"[..]))).unwrap();
}

fn measure(db: &WriteStore, shape: &str) {
    if shape == "stale" {
        for k in (0..ROWS).step_by(64) {
            db.put(&k.to_le_bytes(), &(k * 19).to_le_bytes(), None).unwrap();
        }
    }
    fs::write("/proc/self/clear_refs", "5").unwrap();
    let rss = metric("/proc/self/status", "VmRSS:");
    let origin = Instant::now();
    let (send, recv) = mpsc::sync_channel(0);
    let (a, b, cpu, w, e) = thread::scope(|scope| {
        let cut = scope.spawn(move || {
            send.send(()).unwrap();
            let cpu = metric("/proc/thread-self/schedstat", "");
            let a = origin.elapsed().as_nanos();
            db.checkpoint().unwrap();
            let b = origin.elapsed().as_nanos();
            (a, b, metric("/proc/thread-self/schedstat", "") - cpu)
        });
        recv.recv().unwrap();
        thread::sleep(Duration::from_micros(500));
        let w = origin.elapsed().as_nanos();
        db.put(b"writer", b"published", None).unwrap();
        let e = origin.elapsed().as_nanos();
        let (a, b, cpu) = cut.join().unwrap();
        (a, b, cpu, w, e)
    });
    let peak = metric("/proc/self/status", "VmHWM:");
    println!("{a},{b},{cpu},{w},{e},{rss},{peak}");
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let db = WriteStore::open_with_shards(&args[3], 4).unwrap();
    match args[1].as_str() {
        "seed" => seed(&db, &args[2]),
        "measure" => measure(&db, &args[2]),
        "verify" => verify(&db, &args[2]),
        _ => panic!("unknown phase"),
    }
}
