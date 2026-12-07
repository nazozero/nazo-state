#![cfg(feature = "persistence")]

use nazo_state::{Change, DurableStore, WriteStore};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "nazo-write-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn fixed_prefix_checkpoint_and_format_interoperate_with_sync() {
    let dir = Directory::new();
    let store = WriteStore::open(&dir.0).unwrap();
    assert_eq!(store.written_prefix().unwrap().sequence(), 0);
    store.insert(vec![0], vec![1]).unwrap();
    let prefix = store.written_prefix().unwrap();
    store.insert(vec![0], vec![2]).unwrap();
    assert_eq!(prefix.sequence(), 1);
    assert_eq!(store.written_prefix().unwrap().sequence(), 2);
    prefix.sync().unwrap();
    store.checkpoint().unwrap();
    // A checkpoint replaces all earlier history only with synchronized state.
    prefix.sync().unwrap();
    assert_eq!(store.written_prefix().unwrap().sequence(), 2);
    store.insert(vec![1], vec![3]).unwrap();
    store.sync().unwrap();
    drop(store);
    let store = DurableStore::open(&dir.0).unwrap();
    assert_eq!(store.read(&[0], |v| v.map(|b| b[0])).unwrap(), Some(2));
    assert_eq!(store.read(&[1], |v| v.map(|b| b[0])).unwrap(), Some(3));
    store.insert(vec![2], vec![4]).unwrap();
    drop(store);
    let store = WriteStore::open(&dir.0).unwrap();
    assert_eq!(store.read(&[2], |v| v.map(|b| b[0])).unwrap(), Some(4));
    assert_eq!(store.written_prefix().unwrap().sequence(), 0);
}

#[test]
fn concurrent_transactions_barriers_and_retirement_preserve_atomic_state() {
    let dir = Directory::new();
    let store = WriteStore::open(&dir.0).unwrap();
    for k in 0..8 {
        store.insert(vec![k], vec![0]).unwrap();
    }
    std::thread::scope(|scope| {
        for caller in 0..4 {
            let s = &store;
            scope.spawn(move || {
                for _ in 0..100 {
                    s.transaction([[caller * 2], [caller * 2 + 1]], |v| {
                        let a = v[0].unwrap().value[0] + 1;
                        let b = v[1].unwrap().value[0] + 1;
                        ([Change::set(vec![a]), Change::set(vec![b])], ())
                    })
                    .unwrap();
                }
            });
        }
        let s = &store;
        scope.spawn(move || {
            for _ in 0..12 {
                s.sync().unwrap();
                s.checkpoint().unwrap();
            }
        });
        let s = &store;
        scope.spawn(move || {
            for _ in 0..1000 {
                s.read_many_dyn(&[&[0], &[1], &[2], &[3], &[4], &[5], &[6], &[7]], |v| {
                    for pair in v.as_chunks::<2>().0 {
                        assert_eq!(pair[0], pair[1]);
                    }
                })
                .unwrap();
            }
        });
    });
    store.sync().unwrap();
    drop(store);
    let store = WriteStore::open(&dir.0).unwrap();
    for k in 0..8 {
        assert_eq!(store.read(&[k], |v| v.map(|b| b[0])).unwrap(), Some(100));
    }
}

// Linux syscall faults are activated only by the external runner. Keeping this
// separate prevents preload/environment state from leaking into concurrent tests.
#[test]
#[ignore]
fn write_fault_worker() {
    let dir = PathBuf::from(std::env::var_os("NAZO_WRITE_DIR").unwrap());
    let phase = std::env::var("NAZO_WRITE_PHASE").unwrap();
    let store = WriteStore::open(&dir).unwrap();
    if phase == "reopen" {
        let expected: u8 = std::env::var("NAZO_WRITE_EXPECT").unwrap().parse().unwrap();
        assert_eq!(
            store.read(&[0], |v| v.map(|b| b[0])).unwrap(),
            Some(expected)
        );
        assert_eq!(
            store.read(&[1], |v| v.map(|b| b[0])).unwrap(),
            Some(expected)
        );
        store.insert(vec![2], vec![3]).unwrap();
        store.sync().unwrap();
        println!("RECOVERED {expected}");
        return;
    }
    store
        .transaction([[0], [1]], |_| {
            ([Change::set(vec![1]), Change::set(vec![1])], ())
        })
        .unwrap();
    store.sync().unwrap();
    fs::copy(dir.join("state.wal"), dir.join("synced-prefix")).unwrap();
    fs::write(dir.join("armed"), b"1").unwrap();
    let result = store.transaction([[0], [1]], |_| {
        ([Change::set(vec![2]), Change::set(vec![2])], ())
    });
    let result = if phase.contains("sync") {
        result.unwrap();
        assert_eq!(store.read(&[0], |v| v.map(|b| b[0])).unwrap(), Some(2));
        fs::write(dir.join("published"), b"2").unwrap();
        store.sync()
    } else if phase.contains("checkpoint") {
        result.unwrap();
        store.checkpoint()
    } else {
        result
    };
    if phase.starts_with("kill") || phase == "ack" || phase == "short-ok" || phase == "eintr-ok" {
        result.unwrap();
        fs::write(dir.join("ack"), b"2").unwrap();
        if phase == "short-ok" || phase == "eintr-ok" {
            return;
        }
        loop {
            std::thread::park();
        }
    }
    assert!(result.is_err(), "fault was not injected");
    assert!(
        store
            .read(&[0], |_| panic!("poison read callback"))
            .is_err()
    );
    assert!(
        store
            .update(&[0], |_| -> (Change<Vec<u8>>, ()) {
                panic!("poison write callback")
            })
            .is_err()
    );
    assert!(
        store
            .transaction([[0], [1]], |_| -> ([Change<Vec<u8>>; 2], ()) {
                panic!("poison transaction")
            })
            .is_err()
    );
    assert!(store.written_prefix().is_err());
    assert!(store.sync().is_err());
    assert!(store.checkpoint().is_err());
    println!("POISON {:?}", result.unwrap_err().kind());
}
