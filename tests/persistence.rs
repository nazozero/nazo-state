#![cfg(feature = "persistence")]
#[path = "../examples/consume_once/redeem.rs"]
mod redeem;

use nazo_state::{Change, DurableStore};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

static NEXT: AtomicU64 = AtomicU64::new(0);
struct Directory(PathBuf);
impl Directory {
    fn new() -> Self {
        let root = std::env::var_os("NAZO_TEST_DIRECTORY")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        Self(root.join(format!(
            "nazo-durable-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        )))
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn typed_transactions_and_consumption_survive_reopening() {
    let dir = Directory::new();
    {
        let store = DurableStore::open(&dir.0).unwrap();
        store.insert("token".into(), vec![1, 2, 3]).unwrap();
        store
            .transaction(["token", "receipt"], |e| {
                assert_eq!(e[0].unwrap().value, &[1, 2, 3]);
                ([Change::Delete, Change::set(vec![4, 5])], ())
            })
            .unwrap();
    }
    let store = DurableStore::open(&dir.0).unwrap();
    assert_eq!(
        store.read(b"token", |v| v.map(<[u8]>::to_vec)).unwrap(),
        None
    );
    assert_eq!(
        store.read(b"receipt", |v| v.map(<[u8]>::to_vec)).unwrap(),
        Some(vec![4, 5])
    );
    assert_eq!(store.remove(b"token").unwrap(), None);
}

#[test]
fn expired_overwrite_never_revives_previous_value() {
    let dir = Directory::new();
    {
        let store = DurableStore::open(&dir.0).unwrap();
        store.insert(vec![1], vec![7]).unwrap();
        store
            .insert_until(vec![1], vec![8], Instant::now() - Duration::from_secs(1))
            .unwrap();
        store
            .insert_until(vec![2], vec![9], Instant::now() + Duration::from_millis(30))
            .unwrap();
    }
    std::thread::sleep(Duration::from_millis(50));
    let store = DurableStore::open(&dir.0).unwrap();
    assert_eq!(store.read(&[1], |v| v.map(|b| b[0])).unwrap(), None);
    assert_eq!(store.read(&[2], |v| v.map(|b| b[0])).unwrap(), None);
}

#[test]
fn checkpoint_preserves_live_state_and_supports_subsequent_writes() {
    let dir = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::open(&dir.0).unwrap());
    {
        let store = DurableStore::open(&dir.0).unwrap();
        for i in 0..100 {
            store.insert(vec![1], vec![i]).unwrap();
        }
        store
            .insert_until(
                vec![2],
                vec![50],
                Instant::now() + Duration::from_secs(3600),
            )
            .unwrap();
        store
            .insert_until(vec![3], vec![60], Instant::now() - Duration::from_secs(1))
            .unwrap();
        let before = std::fs::metadata(dir.0.join("state.wal")).unwrap().len();
        store.checkpoint().unwrap();
        let after = std::fs::metadata(dir.0.join("state.wal")).unwrap().len();
        assert!(after < before / 10);
        store.insert(vec![4], vec![70]).unwrap();
    }
    let store = DurableStore::open(&dir.0).unwrap();
    assert_eq!(store.read(&[1], |v| v.map(|b| b[0])).unwrap(), Some(99));
    assert_eq!(store.read(&[2], |v| v.map(|b| b[0])).unwrap(), Some(50));
    assert_eq!(store.read(&[3], |v| v.map(|b| b[0])).unwrap(), None);
    assert_eq!(store.read(&[4], |v| v.map(|b| b[0])).unwrap(), Some(70));
}

#[test]
fn checkpoint_failure_poisoning_is_visible_to_every_api() {
    let dir = Directory::new();
    // This control inspects or faults the single WAL directly.
    drop(nazo_state::WriteStore::open(&dir.0).unwrap());
    let store = DurableStore::open(&dir.0).unwrap();
    let prepared = store.prepare_read(&[1]);
    store.insert(vec![1], vec![7]).unwrap();
    std::fs::create_dir(dir.0.join("checkpoint.tmp")).unwrap();
    assert!(store.checkpoint().is_err());
    assert!(store.read(&[1], |v| v.map(|b| b[0])).is_err());
    assert!(prepared.read(|v| v.map(|b| b[0])).is_err());
    assert!(store.insert(vec![2], vec![8]).is_err());
    assert!(store.update([1], |_| (Change::Keep, ())).is_err());
    // Reading an absent token may still fail on an unhealthy persistent store.
    assert!(redeem::consume_once(&store, &[0], &[2], |_| unreachable!()).is_err());
    assert!(
        store
            .transaction([[1], [2]], |_| ([Change::Keep, Change::Keep], ()))
            .is_err()
    );
    let direct = store
        .transaction::<2, ()>([[0], [0]], |_| unreachable!())
        .unwrap_err();
    let consumed = redeem::consume_once(&store, &[0], &[0], |_| unreachable!()).unwrap_err();
    assert_eq!(direct.kind(), consumed.kind());
    assert_eq!(direct.to_string(), consumed.to_string());
    drop(store);
    let store = DurableStore::open(&dir.0).unwrap();
    assert_eq!(store.read(&[1], |v| v.map(|b| b[0])).unwrap(), Some(7));
    assert_eq!(store.read(&[2], |v| v.map(|b| b[0])).unwrap(), None);
}

#[test]
fn consumed_expired_and_duplicate_tokens_preserve_the_receipt() -> std::io::Result<()> {
    let dir = Directory::new();
    let store = nazo_state::WriteStore::open(&dir.0)?;
    assert_eq!(
        redeem::consume_once(&store, b"missing", b"missing", |_| unreachable!())
            .unwrap_err()
            .kind(),
        std::io::ErrorKind::InvalidInput
    );
    store.insert_until(
        b"token".to_vec(),
        vec![7],
        Instant::now() - Duration::from_secs(1),
    )?;
    assert!(!redeem::consume_once(
        &store,
        b"token",
        b"receipt",
        |_| unreachable!()
    )?);
    store.insert(b"receipt".to_vec(), vec![9])?;
    store.insert(b"token".to_vec(), vec![7])?;
    assert!(!redeem::consume_once(
        &store,
        b"token",
        b"receipt",
        |_| unreachable!()
    )?);
    assert!(store.read(b"token", |v| v == Some(&[7][..]))?);
    assert!(store.read(b"receipt", |v| v == Some(&[9][..]))?);

    store.remove(b"receipt")?;
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ =
                redeem::consume_once(&store, b"token", b"receipt", |_| panic!("receipt builder"));
        }))
        .is_err()
    );
    drop(store);
    let store = nazo_state::WriteStore::open(&dir.0)?;
    assert!(store.read(b"token", |v| v == Some(&[7][..]))?);
    assert!(store.read(b"receipt", |v| v.is_none())?);
    Ok(())
}

#[test]
fn concurrent_redemptions_build_one_receipt() -> std::io::Result<()> {
    let dir = Directory::new();
    let store = DurableStore::open(&dir.0)?;
    store.insert(b"token".to_vec(), vec![7])?;
    let ready = std::sync::Barrier::new(8);
    let builders = AtomicU64::new(0);
    let winners = std::thread::scope(|s| {
        let mut workers = Vec::new();
        for i in 0..8u8 {
            let (store, ready, builders) = (&store, &ready, &builders);
            workers.push(s.spawn(move || {
                ready.wait();
                redeem::consume_once(store, b"token", &[i], |token| {
                    builders.fetch_add(1, Ordering::Relaxed);
                    token.to_vec()
                })
                .unwrap()
            }));
        }
        workers
            .into_iter()
            .map(|h| usize::from(h.join().unwrap()))
            .sum::<usize>()
    });
    assert_eq!(winners, 1);
    assert_eq!(builders.load(Ordering::Relaxed), 1);
    drop(store);
    let store = DurableStore::open(&dir.0)?;
    assert!(store.read(b"token", |v| v.is_none())?);
    let mut receipts = 0;
    for i in 0..8u8 {
        receipts += usize::from(store.read(&[i], |v| v == Some(&[7][..]))?);
    }
    assert_eq!(receipts, 1);
    Ok(())
}
