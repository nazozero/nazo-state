use nazo_state::{DurableStore, Store};
use std::{
    thread,
    time::{Duration, Instant},
};

fn key(s: &str) -> Vec<u8> {
    s.as_bytes().to_vec()
}

fn elapsed(at: Instant) {
    thread::sleep(at.saturating_duration_since(Instant::now()) + Duration::from_millis(2));
}

fn main() -> std::io::Result<()> {
    let root = std::env::args_os().nth(1).expect("owned WAL directory");
    let expired_only = || vec![key("expired"), key("missing"), key("expired")];
    let live_only = || vec![key("live"), key("live"), key("missing")];

    let mem = Store::<Vec<u8>, Vec<u8>>::with_shards(0, 4);
    let at = Instant::now() + Duration::from_millis(80);
    mem.insert_until(key("expired"), key("old"), at);
    mem.insert(key("live"), key("kept"));
    elapsed(at);
    assert!(mem.read(b"expired".as_slice(), |v| v.is_none()));
    assert_eq!(mem.resident_len(), 2);
    assert_eq!(mem.remove_many_owned(expired_only()).unwrap(), 0);
    assert_eq!(mem.resident_len(), 1);
    assert_eq!(mem.remove_many_owned(live_only()).unwrap(), 1);
    assert_eq!(mem.resident_len(), 0);

    let db = DurableStore::<Vec<u8>, Vec<u8>>::open_with_shards(&root, 4)?;
    let at = Instant::now() + Duration::from_millis(100);
    db.insert_until(key("expired"), key("old"), at)?;
    db.insert(key("live"), key("kept"))?;
    elapsed(at);
    assert!(db.read(b"expired".as_slice(), |v| v.is_none())?);
    assert_eq!(db.resident_len()?, 2);
    let wal = std::path::Path::new(&root).join("state.wal");
    let pre = std::fs::metadata(&wal)?.len();
    assert_eq!(db.remove_many_owned(expired_only())?, 0);
    let after_expired = std::fs::metadata(&wal)?.len();
    assert!(after_expired > pre);
    assert_eq!(db.resident_len()?, 1);
    assert_eq!(db.remove_many_owned(live_only())?, 1);
    assert_eq!(db.resident_len()?, 0);
    let after_live = std::fs::metadata(wal)?.len();
    assert!(after_live > after_expired);
    drop(db);
    let reopened = DurableStore::<Vec<u8>, Vec<u8>>::open_with_shards(root, 4)?;
    assert_eq!(reopened.resident_len()?, 0);
    println!(
        "{{\"memory_residents\":[2,1,0],\"sync_residents\":[2,1,0],\"delete_replies\":[0,1],\"reopen_residents\":0,\"before_delete\":{pre},\"after_expired_delete\":{after_expired},\"after_live_delete\":{after_live}}}"
    );
    Ok(())
}
