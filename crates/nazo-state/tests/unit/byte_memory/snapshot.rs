use super::*;
use std::collections::BTreeMap;
use std::sync::{Mutex, mpsc};
use std::thread;

fn put(table: &mut MemoryShard, key: u8, value: u8) {
    table.apply(Arc::from([key]), Some(Arc::new(vec![value])));
}

fn remove(table: &mut MemoryShard, key: u8) {
    table.apply(Arc::from([key]), None);
}

fn sorted(rows: Vec<Row>) -> BTreeMap<u8, u8> {
    let mut result = BTreeMap::new();
    for (key, value) in rows {
        assert_eq!(result.insert(key[0], value[0]), None, "duplicate cut key");
    }
    result
}

#[test]
fn long_keys_share_queue_ownership_and_survive_swap_delete_during_a_cut() {
    let mut table = MemoryShard::default();
    let short: Arc<[u8]> = Arc::from([1]);
    let a: Arc<[u8]> = Arc::from(vec![0x41; 131_071]);
    let b: Arc<[u8]> = Arc::from(vec![0x42; 4096]);
    let value = Arc::new(vec![42; 16384]);
    for k in [&short, &a, &b] {
        table.apply(k.clone(), Some(value.clone()));
    }
    assert_eq!(Arc::strong_count(&a), 3); // caller, scan directory, primary index
    assert_eq!(table.get(&b).unwrap().as_ptr(), value.as_ptr());
    table.begin_snapshot();
    table.apply(short.clone(), None);
    table.apply(a.clone(), Some(Arc::new(vec![7])));
    table.apply(b.clone(), None);
    let mut rows = Vec::new();
    while !table.snapshot_chunk(1, &mut rows) {}
    assert_eq!(rows.len(), 3);
    for (i, k) in [&short, &a, &b].into_iter().enumerate() {
        assert!(Arc::ptr_eq(k, &rows[i].0));
        assert!(Arc::ptr_eq(&value, &rows[i].1));
    }
    drop(table.end_snapshot());
    assert_eq!(table.get(&a), Some(&[7][..]));
    assert_eq!(table.get(&b), None);
    drop(rows);
    assert_eq!(Arc::strong_count(&b), 1);
}

#[test]
fn cut_survives_dense_swaps_tail_reuse_and_repeated_overwrites() {
    let mut table = MemoryShard::default();
    for key in 0..8 {
        put(&mut table, key, key + 10);
    }
    table.begin_snapshot();
    let mut out = Vec::new();
    assert!(!table.snapshot_chunk(2, &mut out));
    // Moving an unscanned tail into an already captured slot still needs
    // to preserve the tail's old row.
    remove(&mut table, 0);
    remove(&mut table, 3);
    remove(&mut table, 5);
    put(&mut table, 8, 50);
    put(&mut table, 9, 51);
    put(&mut table, 0, 52);
    for _ in 0..10 {
        put(&mut table, 4, 53);
    }
    assert!(table.snapshot_chunk(usize::MAX, &mut out));
    drop(table.end_snapshot());
    assert_eq!(sorted(out), (0..8).map(|key| (key, key + 10)).collect());
    assert_eq!(table.get(&[0]), Some([52].as_slice()));
    assert_eq!(table.get(&[3]), None);
    assert_eq!(table.get(&[4]), Some([53].as_slice()));
}

#[test]
fn random_edits_match_an_independent_cut_oracle() {
    let mut table = MemoryShard::default();
    let mut live = BTreeMap::new();
    let mut seed = 42u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for round in 0..256 {
        let expected = live.clone();
        table.begin_snapshot();
        let mut out = Vec::new();
        loop {
            for _ in 0..12 {
                let n = next();
                let key = (n % 63) as u8;
                if n & 256 != 0 {
                    let value = (n >> 24) as u8;
                    put(&mut table, key, value);
                    live.insert(key, value);
                } else {
                    remove(&mut table, key);
                    live.remove(&key);
                }
            }
            let before = out.len();
            let chunk = (next() % 7 + 1) as usize;
            let complete = table.snapshot_chunk(chunk, &mut out);
            assert!(out.len() - before <= chunk);
            if complete {
                break;
            }
        }
        assert_eq!(sorted(out), expected, "cut {round}");
        drop(table.end_snapshot());
        assert_eq!(table.rows.len(), live.len());
        for (&key, &value) in &live {
            assert_eq!(table.get(&[key]), Some([value].as_slice()));
        }
    }
}

#[test]
fn worker_holds_output_rows_while_writer_updates_and_deletes() {
    let table = Mutex::new(MemoryShard::default());
    {
        let mut state = table.lock().unwrap();
        for key in 0..4 {
            put(&mut state, key, key);
        }
        state.begin_snapshot();
    }
    let (has_chunk, received_chunk) = mpsc::channel();
    let (finished, resume) = mpsc::channel();
    thread::scope(|scope| {
        let table = &table;
        let worker = scope.spawn(move || {
            let mut out = Vec::new();
            assert!(!table.lock().unwrap().snapshot_chunk(1, &mut out));
            has_chunk.send(()).unwrap();
            resume.recv().unwrap();
            assert!(table.lock().unwrap().snapshot_chunk(3, &mut out));
            let retired = table.lock().unwrap().end_snapshot();
            drop(retired);
            sorted(out)
        });
        received_chunk.recv().unwrap();
        {
            let mut state = table.lock().unwrap();
            remove(&mut state, 0);
            put(&mut state, 1, 9);
            remove(&mut state, 2);
            put(&mut state, 4, 12);
        }
        finished.send(()).unwrap();
        assert_eq!(worker.join().unwrap(), (0..4).map(|n| (n, n)).collect());
    });
}

#[test]
fn abort_releases_saved_values_after_unlock_and_next_cut_starts_clean() {
    let table = Mutex::new(MemoryShard::default());
    let original = Arc::new(vec![42]);
    let weak = Arc::downgrade(&original);
    {
        let mut state = table.lock().unwrap();
        state.apply(Arc::from([1]), Some(original));
        state.begin_snapshot();
        put(&mut state, 1, 7);
    }
    let retired = table.lock().unwrap().end_snapshot();
    assert!(weak.upgrade().is_some());
    drop(retired);
    assert!(weak.upgrade().is_none());
    let mut state = table.lock().unwrap();
    state.begin_snapshot();
    let mut out = Vec::new();
    assert!(state.snapshot_chunk(1, &mut out));
    drop(state.end_snapshot());
    assert_eq!(sorted(out), [(1, 7)].into_iter().collect());
}
