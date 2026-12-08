use nazo_state::{DurableStore, WriteStore};
use std::{env, fs, io, path::Path, sync::mpsc, thread, time::{Duration, Instant}};

const CALLS: usize = 16;

fn verify(dir: &Path) -> io::Result<()> {
    let keys = fs::read(dir.join("key-order"))?;
    let store = WriteStore::open(dir.join("db"))?;
    for (i, key) in keys.chunks_exact(8).enumerate() {
        if keys[(i + 1) * 8..].chunks_exact(8).any(|later| later == key) { continue; }
        store.read(key, |v| assert_eq!(v, Some(&(i as u64).to_le_bytes()[..])))?;
        assert_eq!(store.ttl(key)?, Some(None));
    }
    Ok(())
}

fn run(dir: &Path, mode: &str) -> io::Result<()> {
    if mode == "verify" { return verify(dir); }
    let path = dir.join("db");
    drop(WriteStore::open(&path)?);
    let store = DurableStore::open_with_shards(&path, 8)?;
    let anchor = 0u64.to_le_bytes();
    let same = (1u64..).map(u64::to_le_bytes)
        .filter(|k| store.study_shard(k) == store.study_shard(&anchor))
        .take(4).collect::<Vec<_>>();
    let independent = (1u64..).map(u64::to_le_bytes)
        .find(|k| store.study_shard(k) != store.study_shard(&anchor)).unwrap();
    let keys: Vec<_> = (0..CALLS).map(|i| same[i % same.len()]).collect();
    fs::write(dir.join("key-order"), keys.concat())?;
    for key in &same {
        store.put(key, b"old", Some(Instant::now()+Duration::from_secs(60)))?;
    }
    let (locked, ready) = mpsc::channel();
    let (release, hold) = mpsc::channel();
    thread::scope(|scope| -> io::Result<()> {
        let store = &store;
        scope.spawn(move || store.read(&anchor, |_| {
            locked.send(()).unwrap();
            hold.recv().unwrap();
        }).unwrap());
        ready.recv().unwrap();
        let mut writers = Vec::new();
        for (i, key) in keys.iter().enumerate() {
            writers.push(scope.spawn(move || {
                let result = store.put(key, &(i as u64).to_le_bytes(), None);
                if result.is_ok() { fs::write(dir.join(format!("ack-{i}")), [])?; }
                result
            }));
            let start = Instant::now();
            while store.study_waiting(&anchor) != i+1 {
                assert!(start.elapsed() < Duration::from_secs(10), "ready group timed out");
                thread::yield_now();
            }
        }
        // An unrelated shard can mutate while this whole group waits for its reader.
        store.put(&independent, b"free", None)?;
        fs::write(dir.join("arm"), [])?;
        release.send(()).unwrap();
        for writer in writers {
            let response = writer.join().unwrap();
            if mode == "error" { assert!(response.is_err()); } else { response?; }
        }
        Ok(())
    })?;
    if mode == "error" {
        assert!(store.read(&independent, |_| ()).is_err());
    } else {
        for (i, key) in keys.iter().enumerate().rev().take(4) {
            store.read(key, |v| assert_eq!(v, Some(&(i as u64).to_le_bytes()[..])))?;
            assert_eq!(store.ttl(key)?, Some(None));
        }
    }
    fs::write(dir.join("done"), [])?;
    if mode == "ack-kill" { loop { thread::park(); } }
    drop(store);
    verify(dir)
}

fn main() -> io::Result<()> {
    let args: Vec<_> = env::args().collect();
    run(Path::new(&args[1]), &args[2])
}
