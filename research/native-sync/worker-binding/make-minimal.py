#!/usr/bin/env python3
"""Remove the screening branch and the now-unused key-routing plumbing."""
from pathlib import Path
import sys

root, base = map(Path, sys.argv[1:])
for name in ("src/store.rs","src/store/batch.rs"):
    (root/name).write_bytes((base/name).read_bytes())

p=root/"src/durable.rs"
s=p.read_text()
edits=[
    ("    fn append(&self, shard: usize, bytes:", "    fn append(&self, bytes:"),
    ("journal.append(shard, bytes)","journal.append(bytes)"),
    ("|shard, key, value, expires_at|", "|key, value, expires_at|"),
    ("|shard, keys, changes|","|keys, changes|"),
    ("|shard, key, change|","|key, change|"),
    ("self.append(shard, ","self.append("),
    ("self.append(self.inner.shard_for(items[0].hash), &operations)","self.append(&operations)"),
    ("fn append(&self, shard: usize, operations:", "fn append(&self, operations:"),
    ("store.journal.append(0, vec![0])","store.journal.append(vec![0])"),
    ("    /// Experimental four-lane format. Complete transactions are assigned to\n    /// the lane of one already-locked shard. Reopen with this constructor.",
     "    /// Experimental four-lane format. A calling thread uses one journal.\n    /// Each complete transaction remains a single record. Reopen explicitly."),
]
for before,after in edits:
    assert before in s,before
    s=s.replace(before,after)
p.write_text(s)

p=root/"src/partitioned_commit.rs"
s=p.read_text()
a=s.index("#[cfg(test)]\nmod tests")
s=s[:a]
edits=[
    ("//! Per-shard-group admission and single-owner WALs.","//! First-use worker affinity and single-owner WALs."),
    ("    worker_route: bool,\n",""),
    ('            worker_route: std::env::var("NAZO_STUDY_WAL_ROUTE").as_deref() == Ok("worker"),\n',""),
    ("pub(crate) fn append(&self, shard: usize, mut bytes:", "pub(crate) fn append(&self, mut bytes:"),
    ('''        let index = if self.worker_route {
            WORKER_LANE.with(|lane| *lane)
        } else {
            shard % LANES
        };''','''        let index = WORKER_LANE.with(|lane| *lane);'''),
]
for before,after in edits:
    assert before in s,before
    s=s.replace(before,after)
s+='''#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::thread;
    use std::time::{Duration, Instant};

    #[test]
    fn other_lane_progresses_and_failure_wakes_waiters() {
        let directory = std::env::temp_dir()
            .join(format!("nazo-worker-wal-failure-{}", std::process::id()));
        let owner = PartitionedCommitter::open(&directory, |_| Ok(())).unwrap();
        thread::scope(|scope| {
            let (route_tx, route_rx) = mpsc::channel();
            let (go_tx, go_rx) = mpsc::channel();
            let (sender, receiver) = mpsc::channel();
            let owner = &owner;
            scope.spawn(move || {
                route_tx.send(WORKER_LANE.with(|lane| *lane)).unwrap();
                go_rx.recv().unwrap();
                sender.send(owner.append(b"discarded".to_vec())).unwrap();
            });
            let waiting = route_rx.recv().unwrap();
            let working = WORKER_LANE.with(|lane| *lane);
            assert_ne!(waiting,working);
            let parked = owner.lanes[waiting].state.lock().journal.take().unwrap();
            go_tx.send(()).unwrap();
            let until = Instant::now() + Duration::from_secs(5);
            while owner.lanes[waiting].state.lock().pending.is_empty() {
                assert!(Instant::now() < until, "worker request never queued");
                thread::yield_now();
            }
            owner.append(b"acknowledged".to_vec()).unwrap();
            assert!(receiver.try_recv().is_err());
            owner.lanes[working].state.lock().journal.as_mut().unwrap().fail_writes();
            assert!(owner.append(b"failed".to_vec()).is_err());
            assert!(receiver.recv_timeout(Duration::from_secs(5)).unwrap().is_err());
            assert!(owner.append(b"not admitted".to_vec()).is_err());
            owner.lanes[waiting].state.lock().journal = Some(parked);
        });
        drop(owner);
        let mut replayed = Vec::new();
        let recovered = PartitionedCommitter::open(&directory, |bytes| {
            replayed.push(bytes.to_vec());
            Ok(())
        }).unwrap();
        drop(recovered);
        std::fs::remove_dir_all(directory).unwrap();
        assert_eq!(replayed, [b"acknowledged".to_vec()]);
    }
}
'''
p.write_text(s)


# Serialized Windows-side research files may have CRLF. Portable Git patches
# use the base archive's LF representation, without altering Rust tokens.
for name in ("src/journal.rs","src/lib.rs","src/parallel_journal.rs","tests/partitioned_checkpoint_edges.rs"):
    p=root/name
    p.write_bytes(p.read_bytes().replace(b"\r\n",b"\n"))
