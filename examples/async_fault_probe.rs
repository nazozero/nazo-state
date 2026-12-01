//! Linux interposition driver; invoked by research/optional-durability/faults/run.py.
#[cfg(feature = "persistence")]
fn main() -> std::io::Result<()> {
    use nazo_state::{AsyncOptions, AsyncStore, Change, DurableStore};
    use std::fs;
    use std::path::PathBuf;
    let path = PathBuf::from(std::env::args_os().nth(1).expect("data path"));
    let mode = std::env::var("NAZO_FAULT_MODE").unwrap();
    let control = PathBuf::from(std::env::var_os("NAZO_FAULT_CONTROL").unwrap());
    let store = AsyncStore::<u64, u64>::open(
        &path,
        AsyncOptions {
            max_pending_bytes: 4096,
            max_pending_records: 2,
            ..AsyncOptions::default()
        },
    )?;
    let protected = store.insert(1, 11)?;
    protected.receipt.wait_durable()?;
    fs::write(control.join("armed"), b"armed")?;
    let accepted = store.transaction([2, 3], |_| ([Change::set(22), Change::set(33)], ()))?;
    println!("accepted {}", accepted.receipt.ticket());
    if mode == "block-write" {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while !control.join("blocked").exists() {
            assert!(
                std::time::Instant::now() < deadline,
                "writer never reached blocked syscall"
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        // All of these must complete before the blocked WAL syscall is released.
        assert_eq!(store.read(&2, |v| v.copied())?, Some(22));
        assert_eq!(store.read(&3, |v| v.copied())?, Some(33));
        let next = store.insert(4, 44)?;
        let error = store
            .transaction([2, 3], |_| ([Change::set(55), Change::set(66)], ()))
            .err()
            .expect("full queue");
        assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
        assert_eq!(store.read(&2, |v| v.copied())?, Some(22));
        assert_eq!(store.read(&3, |v| v.copied())?, Some(33));
        assert_eq!(store.status().pending_records, 2);
        println!("published_and_rejected_before_release true");
        fs::write(control.join("release"), b"release")?;
        next.receipt.wait_durable()?;
        store.finish()?;
    } else {
        let written = accepted.receipt.wait_written();
        let durable = accepted.receipt.wait_durable();
        println!("written {}", written.is_ok());
        println!("durable {}", durable.is_ok());
        assert!(durable.is_err());
        assert_eq!(written.is_ok(), mode == "sync-eio");
        protected.receipt.wait_durable()?;
        assert!(store.insert(5, 55).is_err());
        assert!(store.read(&1, |v| v.copied()).is_err());
        assert!(DurableStore::<u64, u64>::open(&path).is_err());
        println!("failed_closed true");
    }
    drop(store);
    let recovered = DurableStore::<u64, u64>::open(&path)?;
    assert_eq!(recovered.read(&1, |v| v.copied())?, Some(11));
    let pair = (
        recovered.read(&2, |v| v.copied())?,
        recovered.read(&3, |v| v.copied())?,
    );
    assert!(pair == (Some(22), Some(33)) || pair == (None, None));
    if mode == "write-eio" || mode == "partial-enospc" {
        assert_eq!(pair, (None, None));
    }
    if mode == "sync-eio" || mode == "block-write" {
        assert_eq!(pair, (Some(22), Some(33)));
    }
    assert_eq!(recovered.read(&5, |v| v.copied())?, None);
    println!("recovery_atomic true");
    Ok(())
}

#[cfg(not(feature = "persistence"))]
fn main() {}
