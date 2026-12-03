use nazo_shard_persistence::{Config, Engine, WriteError};
use std::{
    fs, io,
    path::Path,
    sync::{
        Arc, Barrier,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
fn put(db: &Engine, k: &[u8], n: u64) {
    let mut v = vec![0; 4096];
    v[..8].copy_from_slice(&n.to_le_bytes());
    let k = Arc::<[u8]>::from(k);
    let v = Arc::new(v);
    loop {
        match db.try_put_shared(&k, &v) {
            Ok(()) => return,
            Err(WriteError::Full) => thread::yield_now(),
            Err(e) => panic!("{e}"),
        }
    }
}
fn get(db: &Engine, k: &[u8]) -> u64 {
    db.read(k, |v| {
        u64::from_le_bytes(v.unwrap()[..8].try_into().unwrap())
    })
}
struct StopOnExit<'a>(&'a AtomicBool);
impl Drop for StopOnExit<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}
fn main() -> io::Result<()> {
    let arg = std::env::args_os().nth(1).unwrap();
    let root = Path::new(&arg);
    fs::create_dir(root)?;
    let cfg = Config {
        shards: 4,
        snapshot_wal_bytes: 32 * 1024,
        ..Config::default()
    };
    let store = Engine::open(root.join("live"), cfg.clone())?;
    let keys: Vec<Vec<u8>> = (0..4)
        .map(|id| {
            (0u64..)
                .map(|x| x.to_le_bytes().to_vec())
                .find(|k| store.shard_for(k) == id)
                .unwrap()
        })
        .collect();
    for k in &keys {
        put(&store, k, 0);
    }
    let quit = AtomicBool::new(false);
    let commits = AtomicU64::new(0);
    let gate = Barrier::new(2);
    let result = thread::scope(|scope| -> io::Result<()> {
        let task = scope.spawn(|| {
            gate.wait();
            let mut n = 0;
            while !quit.load(Ordering::Acquire) {
                n += 1;
                for (i, k) in keys.iter().enumerate() {
                    if i > 0 {
                        assert_eq!(get(&store, &keys[i - 1]), n);
                    }
                    put(&store, k, n);
                }
                commits.store(n, Ordering::Release);
            }
        });
        gate.wait();
        let stop = StopOnExit(&quit);
        let measured = (|| -> io::Result<()> {
            let deadline = Instant::now() + Duration::from_secs(20);
            while (0..4).any(|i| store.stats(i).snapshots < 2) {
                assert!(Instant::now() < deadline, "missing real file rotation");
                thread::yield_now();
            }
            let mut prev = vec![0; 4];
            let mut overlapped = 0;
            for j in 0..12 {
                let a = commits.load(Ordering::Acquire);
                let cut = store.save_checkpoint(root.join("archive"))?;
                assert_eq!(cut.len(), 4);
                let b = commits.load(Ordering::Acquire);
                let dir = root.join(format!("restore-{j}"));
                let reopened = Engine::restore_checkpoint(root.join("archive"), &dir, cfg.clone())?;
                let values: Vec<_> = keys.iter().map(|k| get(&reopened, k)).collect();
                // One logical writer updates four keys in order. Every reachable
                // vector is a prefix of n followed by n-1, or is constant.
                assert!(values.windows(2).all(|w| w[0] >= w[1]));
                assert!(values[0] - values[3] <= 1);
                assert!(values.iter().zip(&prev).all(|(x, y)| x >= y));
                for i in 0..4 {
                    assert_eq!(cut[i], values[i] + 1);
                    assert_eq!(reopened.stats(i).sequence, cut[i]);
                }
                println!(
                    "round={j} sequences={cut:?} values={values:?} complete_chains_during_call={}",
                    b - a
                );
                overlapped += usize::from(b > a);
                prev = values;
                reopened.close()?;
            }
            println!(
                "successfully_restored=12 saves_with_writer_progress={overlapped} rotations={:?}",
                (0..4).map(|i| store.stats(i).snapshots).collect::<Vec<_>>()
            );
            Ok(())
        })();
        drop(stop);
        task.join().unwrap();
        measured
    });
    result?;
    store.close()
}
