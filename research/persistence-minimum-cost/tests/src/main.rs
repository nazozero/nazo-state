//! Linux syscall-boundary fault scenarios for the public durable API.
//! Run with run.py, which arms fault_inject.c only after acknowledged setup.

use nazo_state::{Change, DurableStore};
use std::fs;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

type Store = DurableStore<u64, Vec<u8>>;

fn stable_value() -> Vec<u8> {
    (0..1024).map(|i| (i % 251) as u8).collect()
}

fn receipt_value() -> Vec<u8> {
    (0..4096).map(|i| ((i * 7 + 3) % 251) as u8).collect()
}

fn poisoned(store: &Store, directory: &Path) {
    let called = AtomicBool::new(false);
    assert!(
        store
            .read(&0, |_| called.store(true, Ordering::Relaxed))
            .is_err()
    );
    assert!(
        store
            .prepare_read(&0)
            .read(|_| called.store(true, Ordering::Relaxed))
            .is_err()
    );
    assert!(store.insert(3, vec![3]).is_err());
    assert!(
        store
            .update(0, |_| {
                called.store(true, Ordering::Relaxed);
                (Change::Keep, ())
            })
            .is_err()
    );
    assert!(
        store
            .transaction([0, 3], |_| {
                called.store(true, Ordering::Relaxed);
                ([Change::Keep, Change::Keep], ())
            })
            .is_err()
    );
    assert!(store.remove(0).is_err());
    assert!(store.sweep(4).is_err());
    assert!(store.resident_len().is_err());
    assert!(store.checkpoint().is_err());
    assert!(!called.load(Ordering::Relaxed));
    assert_eq!(
        Store::open(directory).err().unwrap().kind(),
        io::ErrorKind::WouldBlock,
        "an error must not surrender the directory lock"
    );
}

fn verify(store: &Store, expected_committed: Option<bool>) -> bool {
    assert_eq!(
        store.read(&0, |v| v.cloned()).unwrap(),
        Some(stable_value())
    );
    assert!(store.read(&3, |v| v.is_none()).unwrap());
    let token = store.read(&1, |v| v.cloned()).unwrap();
    let receipt = store.read(&2, |v| v.cloned()).unwrap();
    let committed = match (token, receipt) {
        (Some(value), None) if value == [7, 8, 9] => false,
        (None, Some(value)) if value == receipt_value() => true,
        pair => panic!("partial or damaged recovered transaction: {pair:?}"),
    };
    if let Some(expected) = expected_committed {
        assert_eq!(committed, expected);
    }
    committed
}

fn main() {
    let action = std::env::var("NAZO_FAULT_ACTION").unwrap();
    let mode = std::env::var("NAZO_FAULT_MODE").unwrap();
    let directory = std::env::var("NAZO_FAULT_ROOT").unwrap();
    let directory = Path::new(&directory);
    let store = Store::open_with_shards(directory, 4).unwrap();
    store.insert(0, stable_value()).unwrap();
    store.insert(1, vec![7, 8, 9]).unwrap();
    // This is an acknowledged prefix; faults are disabled until this point.
    fs::write(directory.join("fault-armed"), b"armed").unwrap();
    let result = match action.as_str() {
        "append" => store.transaction([1, 2], |entries| {
            assert_eq!(entries[0].unwrap().value, &[7, 8, 9]);
            assert!(entries[1].is_none());
            ([Change::Delete, Change::set(receipt_value())], ())
        }),
        "checkpoint" => store.checkpoint(),
        _ => panic!("unknown action {action}"),
    };
    let marker = fs::read_to_string(directory.join("fault-fired"))
        .expect("the requested syscall fault did not fire");
    fs::remove_file(directory.join("fault-armed")).unwrap();
    let successful = mode.contains("short") || mode.contains("eintr");
    if successful {
        result.unwrap();
        verify(&store, Some(action == "append"));
    } else {
        let error = result.expect_err(&format!("fault was ignored: {mode}: {marker}"));
        if mode == "writev_zero" {
            assert_eq!(error.kind(), io::ErrorKind::WriteZero);
        } else {
            assert_eq!(error.raw_os_error(), Some(5), "expected injected Linux EIO");
        }
        poisoned(&store, directory);
    }
    drop(store);

    let recovered = Store::open_with_shards(directory, 4).unwrap();
    let expected = if action == "checkpoint" {
        Some(false)
    } else if successful {
        Some(true)
    } else if mode.starts_with("writev_") {
        Some(false)
    } else {
        // A failed sync can leave a complete unacknowledged frame in the cache.
        None
    };
    let committed = verify(&recovered, expected);
    recovered.insert(4, vec![4, 5, 6]).unwrap();
    recovered.checkpoint().unwrap();
    drop(recovered);
    let reopened = Store::open(directory).unwrap();
    verify(&reopened, Some(committed));
    assert_eq!(
        reopened.read(&4, |v| v.cloned()).unwrap(),
        Some(vec![4, 5, 6])
    );
    println!(
        "{{\"action\":\"{action}\",\"fault\":\"{mode}\",\"acknowledged\":{successful},\"transaction_recovered\":{committed},\"passed\":true}}"
    );
}
