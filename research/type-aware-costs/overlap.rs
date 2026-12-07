use nazo_state::WriteStore;
use std::{
    env, fs,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

fn rows() -> u64 {
    env::var("CP_ROWS").unwrap().parse().unwrap()
}
fn val(k: u64) -> Vec<u8> {
    vec![k as u8; env::var("CP_WIDTH").unwrap().parse().unwrap()]
}

fn metric(path: &str, field: &str) -> u64 {
    let text = fs::read_to_string(path).unwrap();
    let line = if field.is_empty() {
        text.as_str()
    } else {
        text.lines()
            .find_map(|line| line.strip_prefix(field))
            .unwrap()
    };
    line.split_whitespace().next().unwrap().parse().unwrap()
}

#[repr(C)]
struct Timespec {
    seconds: i64,
    nanoseconds: i64,
}
unsafe extern "C" {
    fn clock_gettime(clock: i32, stamp: *mut Timespec) -> i32;
}
fn thread_cpu_ns() -> u64 {
    let mut stamp = Timespec {
        seconds: 0,
        nanoseconds: 0,
    };
    // Linux CLOCK_THREAD_CPUTIME_ID.
    assert_eq!(unsafe { clock_gettime(3, &mut stamp) }, 0);
    stamp.seconds as u64 * 1_000_000_000 + stamp.nanoseconds as u64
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
    for start in (0..rows()).step_by(64) {
        let rows = (start..(start + 64).min(rows()))
            .map(|k| (k.to_le_bytes().to_vec(), val(k)))
            .collect();
        db.replace_many_owned(rows).unwrap();
    }
    let deadline = Instant::now() + Duration::from_secs(24 * 3600);
    if let Some(step) = cadence(shape) {
        for k in (0..rows()).step_by(step) {
            db.put(&k.to_le_bytes(), &val(k), Some(deadline)).unwrap();
        }
    }
    db.sync().unwrap();
}

fn verify(db: &WriteStore, shape: &str) {
    assert_eq!(db.resident_len().unwrap() as u64, rows() + 1);
    for k in 0..rows() {
        db.read(&k.to_le_bytes(), |v| assert_eq!(v, Some(&val(k)[..])))
            .unwrap();
        let expires = shape != "stale" && cadence(shape).is_some_and(|step| k % step as u64 == 0);
        let ttl = db.ttl(&k.to_le_bytes()).unwrap().unwrap();
        assert_eq!(ttl.is_some(), expires);
        if let Some(ttl) = ttl {
            assert!((23 * 3600..=24 * 3600 + 60).contains(&ttl.as_secs()));
        }
    }
    db.read(b"writer", |v| assert_eq!(v, Some(&b"published"[..])))
        .unwrap();
}

fn measure(db: &WriteStore, shape: &str) {
    if shape == "stale" {
        for k in (0..rows()).step_by(64) {
            db.put(&k.to_le_bytes(), &val(k), None).unwrap();
        }
    }
    fs::write("/proc/self/clear_refs", "5").unwrap();
    let rss = metric("/proc/self/status", "VmRSS:");
    let origin = Instant::now();
    let (send, recv) = mpsc::sync_channel(0);
    let (a, b, cpu, w, e) = thread::scope(|scope| {
        let cut = scope.spawn(move || {
            send.send(()).unwrap();
            let cpu = thread_cpu_ns();
            let a = origin.elapsed().as_nanos();
            db.checkpoint().unwrap();
            let b = origin.elapsed().as_nanos();
            (a, b, thread_cpu_ns() - cpu)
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
