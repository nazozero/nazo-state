//! Separate schedules for ungated batching and controlled independent ACKs.
//! Run with one new directory under tmpfs. See CONCURRENCY.md.
use fold_probe::Store;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::{Arc, Barrier, mpsc};
use std::thread;
use std::time::{Duration, Instant};

fn key(id: u64) -> Vec<u8> {
    id.to_le_bytes().to_vec()
}
fn put(store: &Store, lane: usize, id: u64, last: u8) -> io::Result<()> {
    store.commit(lane, vec![(key(id), Some(vec![last; 32]))])
}

fn natural(path: &Path, clients: usize, rounds: u8) -> io::Result<()> {
    let db = Arc::new(Store::open(path, true)?);
    let before = db.cost();
    let start = Arc::new(Barrier::new(clients));
    thread::scope(|scope| -> io::Result<()> {
        let mut threads = Vec::new();
        for id in 0..clients {
            let (db, start) = (Arc::clone(&db), Arc::clone(&start));
            threads.push(scope.spawn(move || -> io::Result<()> {
                start.wait();
                for value in 1..=rounds {
                    put(&db, 0, id as u64, value)?;
                }
                Ok(())
            }));
        }
        for thread in threads {
            thread.join().unwrap()?;
        }
        Ok(())
    })?;
    let after = db.cost();
    let commits = clients * usize::from(rounds);
    let syncs = after.file_sync - before.file_sync;
    let bytes = after.write - before.write;
    assert_eq!(bytes, (commits * 64) as u64);
    assert_eq!(after.dir_sync, before.dir_sync);
    assert!(syncs > 0 && syncs <= commits as u64);
    if clients == 1 {
        assert_eq!(syncs, commits as u64);
    }
    drop(db);
    let opened = Store::open(path, false)?;
    for id in 0..clients {
        assert_eq!(opened.get(&key(id as u64))?, Some(vec![rounds; 32]));
    }
    println!("natural\t{clients}\t{commits}\t{syncs}\t{bytes}");
    Ok(())
}

fn wait_for(mut predicate: impl FnMut() -> bool, what: &str) {
    let until = Instant::now() + Duration::from_secs(8);
    while !predicate() {
        assert!(Instant::now() < until, "timeout waiting for {what}");
        thread::sleep(Duration::from_millis(1));
    }
}

fn controlled(path: &Path) -> io::Result<()> {
    const FOLLOWERS: u64 = 10;
    const INDEPENDENT: u64 = 8;
    let gate =
        std::env::var_os("FOLD_GATE").ok_or_else(|| io::Error::other("missing FOLD_GATE"))?;
    let gate = Path::new(&gate);
    let db = Arc::new(Store::open(path, true)?);
    let start = db.cost();
    let (send_a, recv_a) = mpsc::channel();
    let (send_b, recv_b) = mpsc::channel();
    fs::write(gate.join("armed0"), [])?;
    let (waiting_frames, gated_b) = thread::scope(|scope| -> io::Result<(u64, u64)> {
        let mut threads = Vec::new();
        let spawn = |lane: usize, id: u64, send: mpsc::Sender<u64>| {
            let db = Arc::clone(&db);
            scope.spawn(move || -> io::Result<()> {
                put(&db, lane, id, 1)?;
                send.send(id).unwrap();
                Ok(())
            })
        };
        threads.push(spawn(0, 0, send_a.clone()));
        wait_for(|| gate.join("entered1").exists(), "first lane-0 sync");
        for id in 100..100 + INDEPENDENT {
            threads.push(spawn(1, id, send_b.clone()));
        }
        let gated_b = recv_b
            .recv_timeout(Duration::from_secs(8))
            .expect("independent ACK blocked by lane-0");
        for id in 1..=FOLLOWERS {
            threads.push(spawn(0, id, send_a.clone()));
        }
        let blocks = || fs::metadata(path.join("lane-0")).unwrap().len() / 64;
        wait_for(|| blocks() >= 3, "two additional completed frame appends");
        assert!(recv_a.try_recv().is_err());
        let frames = blocks();
        fs::write(gate.join("release1"), [])?;
        wait_for(|| gate.join("entered2").exists(), "second lane-0 sync");
        assert_eq!(recv_a.recv_timeout(Duration::from_secs(8)).unwrap(), 0);
        assert!(recv_a.try_recv().is_err());
        fs::write(gate.join("release2"), [])?;
        for thread in threads {
            thread.join().unwrap()?;
        }
        assert_eq!(recv_a.try_iter().count(), FOLLOWERS as usize);
        assert_eq!(recv_b.try_iter().count() + 1, INDEPENDENT as usize);
        Ok((frames, gated_b))
    })?;
    // All eight unrelated requests could complete in one sync on their lane.
    // The number of lane-0 calls is separately counted by the interposer below.
    let cost = db.cost();
    drop(db);
    let count_file = gate.join("calls0");
    // Disarm before reopening, whose namespace-sealing syncs are outside the interval.
    fs::remove_file(gate.join("armed0"))?;
    let lane_syncs = fs::metadata(&count_file)?.len();
    assert!((2..=FOLLOWERS).contains(&lane_syncs));
    let opened = Store::open(path, false)?;
    for id in (0..=FOLLOWERS).chain(100..100 + INDEPENDENT) {
        assert_eq!(opened.get(&key(id))?, Some(vec![1; 32]));
    }
    println!(
        "controlled\tlane0_commits={}\tlane0_syncs={}\tframes_before_release1={}\tlane1_ack_id_before_release1={}\tfirst_ack_id_before_release2=0\tfollower_acks_before_release2=0\tall_lane_syncs={}\trecovered={}",
        1 + FOLLOWERS,
        lane_syncs,
        waiting_frames,
        gated_b,
        cost.file_sync - start.file_sync,
        1 + FOLLOWERS + INDEPENDENT
    );
    Ok(())
}

fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args_os().collect();
    if args.len() != 3 {
        return Err(io::Error::other(
            "usage: concurrency natural|controlled NEW_DIR",
        ));
    }
    let path = Path::new(&args[2]);
    fs::create_dir(path)?;
    if args[1] == "controlled" {
        controlled(path)
    } else if args[1] == "natural" {
        for rep in 0..4 {
            for clients in [1, 4, 16] {
                natural(&path.join(format!("r{rep}-c{clients}")), clients, 128)?;
            }
        }
        Ok(())
    } else {
        Err(io::Error::other("unknown mode"))
    }
}
