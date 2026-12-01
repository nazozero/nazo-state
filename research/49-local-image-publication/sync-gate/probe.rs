use nazo_state::DurableStore;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Barrier, mpsc};
use std::thread;
use std::time::{Duration, Instant};

const N: usize = 8;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let do_write = match args[2].as_str() {
        "write" => true,
        "read" => false,
        _ => panic!("expected read/write"),
    };
    let entered = PathBuf::from(std::env::var_os("SYNC_ENTERED").unwrap());
    let release = PathBuf::from(std::env::var_os("SYNC_RELEASE").unwrap());
    let db = DurableStore::<u64, u64>::open_with_shards(&args[1], 64).unwrap();
    for i in 0..N as u64 {
        db.insert(i, 100 + i).unwrap();
    }
    let barrier = Barrier::new(N + 1);
    let (started_tx, started_rx) = mpsc::channel();
    let (done_tx, done_rx) = mpsc::channel();
    let before = thread::scope(|s| {
        let checkpoint = thread::Builder::new().name("syncprobe-ckpt".into())
            .spawn_scoped(s, || db.checkpoint().unwrap()).unwrap();
        let gate_deadline = Instant::now() + Duration::from_secs(10);
        while !entered.exists() {
            assert!(Instant::now() < gate_deadline, "checkpoint.tmp fsync never reached");
            thread::sleep(Duration::from_millis(1));
        }
        for i in 0..N as u64 {
            let (db, barrier) = (&db, &barrier);
            let (started, done) = (started_tx.clone(), done_tx.clone());
            s.spawn(move || {
                barrier.wait();
                started.send(i).unwrap();
                if do_write {
                    assert_eq!(db.insert(i, 200 + i).unwrap(), Some(100 + i));
                } else {
                    assert_eq!(db.read(&i, |v| v.copied()).unwrap(), Some(100 + i));
                }
                done.send(i).unwrap();
            });
        }
        barrier.wait();
        for _ in 0..N {
            started_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        }
        // Equal observation window for all cases; all workers reached their call site.
        thread::sleep(Duration::from_millis(400));
        let before: Vec<_> = done_rx.try_iter().collect();
        assert!(!checkpoint.is_finished());
        fs::OpenOptions::new().write(true).open(&release).unwrap().write_all(b"g").unwrap();
        checkpoint.join().unwrap();
        before
    });
    let mut all = before.clone();
    all.extend(done_rx.try_iter());
    all.sort_unstable();
    assert_eq!(all, (0..N as u64).collect::<Vec<_>>());
    drop(db);
    let reopened = DurableStore::<u64, u64>::open_with_shards(&args[1], 64).unwrap();
    let values: Vec<_> = all.iter().map(|k| reopened.read(k, |v| v.copied()).unwrap().unwrap()).collect();
    let base = if do_write { 200 } else { 100 };
    assert_eq!(values, all.iter().map(|k| base + k).collect::<Vec<_>>());
    println!("gate=1 attempted={} window_ms=400 before={} after={} reopened={values:?}", N, before.len(), N-before.len());
}
