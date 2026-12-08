//! Invoked in a fresh process by sync_study.py for each independent trial.
use super::*;
use std::sync::Barrier;

#[test]
#[ignore = "paired filesystem study, use bench/sync_study.py"]
fn compare_sync() {
    let dir = std::env::var_os("NAZO_GROUP_DIR").unwrap();
    let threads: usize = std::env::var("NAZO_GROUP_THREADS")
        .unwrap()
        .parse()
        .unwrap();
    let separate = std::env::var("NAZO_GROUP_KEYS").unwrap() == "separate";
    let steps: usize = std::env::var("NAZO_GROUP_STEPS").unwrap().parse().unwrap();
    let db = Engine::open_with_shards(&dir, Mode::Sync, 64).unwrap();
    let mut keys = Vec::with_capacity(threads);
    let mut shards = Vec::new();
    for i in 0..u64::MAX {
        let key = i.to_le_bytes();
        let shard = db.route(&key).0;
        if shards.contains(&shard) {
            continue;
        }
        shards.push(shard);
        keys.push(key);
        db.put(&key, 0u64.to_le_bytes().to_vec(), 0).unwrap();
        if keys.len() == if separate { threads } else { 1 } {
            break;
        }
    }
    #[cfg(feature = "group-sync")]
    let before = db
        .journal
        .as_ref()
        .unwrap()
        .group
        .as_ref()
        .unwrap()
        .fences();
    let ready = Barrier::new(threads + 1);
    let (elapsed, mut latency) = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|i| {
                let db = &db;
                let key = keys[i % keys.len()];
                let ready = &ready;
                scope.spawn(move || {
                    let mut times = Vec::with_capacity(steps);
                    ready.wait();
                    for _ in 0..steps {
                        let start = Instant::now();
                        db.update(&key, |row| {
                            let n = u64::from_le_bytes(row.unwrap().value.try_into().unwrap());
                            Ok((Edit::Put((n + 1).to_le_bytes().to_vec(), 0), ()))
                        })
                        .unwrap();
                        times.push(start.elapsed().as_nanos() as u64);
                    }
                    times
                })
            })
            .collect();
        let start = Instant::now();
        ready.wait();
        let times: Vec<_> = handles
            .into_iter()
            .flat_map(|h| h.join().unwrap())
            .collect();
        (start.elapsed(), times)
    });
    #[cfg(feature = "group-sync")]
    let fences = db
        .journal
        .as_ref()
        .unwrap()
        .group
        .as_ref()
        .unwrap()
        .fences()
        - before;
    #[cfg(not(feature = "group-sync"))]
    let fences = (threads * steps) as u64;
    drop(db);
    let reopened = Engine::open_with_shards(dir, Mode::Sync, 64).unwrap();
    for k in &keys {
        let n = reopened
            .read(k, |v| u64::from_le_bytes(v.unwrap().try_into().unwrap()))
            .unwrap();
        assert_eq!(
            n,
            if separate {
                steps as u64
            } else {
                (threads * steps) as u64
            }
        );
    }
    latency.sort_unstable();
    let p99 = latency[(latency.len() * 99).div_ceil(100) - 1];
    println!(
        "SYNC_CSV,{},{},{},{},{},{}",
        threads,
        if separate { "separate" } else { "hot" },
        latency.len(),
        elapsed.as_nanos(),
        p99,
        fences
    );
}
