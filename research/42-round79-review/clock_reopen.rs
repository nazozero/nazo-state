// Copy to examples/ at the fixed repository root. Run with --features fixed-clock.
// This test adds one constructor for deterministic samples; conversion, WAL, checkpoint,
// store, and replay bodies come directly from the candidate's source files.
#![allow(dead_code)]
mod clock {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/clock.rs"));
    pub fn sampled(wall: SystemTime, monotonic: Instant) -> FixedClock {
        FixedClock { wall, monotonic }
    }
}
#[path = "../src/commit.rs"] mod commit;
#[path = "../src/journal.rs"] mod journal;
#[path = "../src/store.rs"] mod store;
#[path = "../src/durable.rs"] mod durable;
pub use clock::FixedClock;
pub use store::{Change, DuplicateKey, EntryRef, PreparedRead, Store, SweepStats};

use durable::DurableStore;
use std::io;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

type Db = DurableStore<u8, u64>;
const KEY: u8 = 7;

fn deadline(db: &Db) -> io::Result<Option<Instant>> {
    db.update(KEY, |entry| (Change::Keep, entry.and_then(|e| e.expires_at)))
}

fn check_restart(dir: &Path, wall_start: SystemTime, checkpoint: bool) -> io::Result<()> {
    let first = clock::sampled(wall_start + Duration::from_nanos(333_333), Instant::now());
    let target = wall_start + Duration::from_secs(40);
    let at = first.to_instant(target).unwrap();
    let db = Db::open_with_shards_and_clock(dir, 4, first)?;
    db.insert_until(KEY, 123, at)?;
    assert_eq!(deadline(&db)?, Some(at));
    if checkpoint { db.checkpoint()?; }
    drop(db);
    let fresh = clock::sampled(wall_start + Duration::from_secs(20), Instant::now());
    let db = Db::open_with_shards_and_clock(dir, 4, fresh)?;
    let recovered = deadline(&db)?.unwrap();
    assert_eq!(fresh.to_wall(recovered), Some(target));
    for neighbor in [target - Duration::from_millis(1), target, target + Duration::from_millis(1)] {
        let other = fresh.to_instant(neighbor).unwrap();
        assert_eq!(other.cmp(&recovered), neighbor.cmp(&target));
    }
    // Advancing the external wall clock would leave the original mapping unchanged.
    // Reopening the same bytes under a newly sampled later UTC drops the key.
    assert!(Instant::now() < recovered);
    drop(db);
    let after_step = clock::sampled(wall_start + Duration::from_secs(60), Instant::now());
    let db = Db::open_with_shards_and_clock(dir, 4, after_step)?;
    assert!(deadline(&db)?.is_none());
    println!("checkpoint={checkpoint} exact inverse after reopen; adjacent +/-1ms ordered; forward adjustment changes live to absent on reopen");
    Ok(())
}

fn check_backward(dir: &Path, origin: SystemTime) -> io::Result<()> {
    let first = clock::sampled(origin, Instant::now());
    let target = origin + Duration::from_secs(2);
    let at = first.to_instant(target).unwrap();
    let db = Db::open_with_shards_and_clock(dir, 4, first)?;
    db.insert_until(KEY, 99, at)?;
    assert_eq!(deadline(&db)?, Some(at));
    std::thread::sleep(at.saturating_duration_since(Instant::now()) + Duration::from_millis(2));
    assert_eq!(db.read(&KEY, |v| v.copied())?, None);
    db.sweep(4)?;
    assert_eq!(db.resident_len()?, 0);
    drop(db);
    // Only the surviving WAL Put is replayed; no later Delete or compacted base.
    let fresh = clock::sampled(origin - Duration::from_secs(20), Instant::now());
    let db = Db::open_with_shards_and_clock(dir, 4, fresh)?;
    assert_eq!(db.read(&KEY, |v| v.copied())?, Some(99));
    assert_eq!(fresh.to_wall(deadline(&db)?.unwrap()), Some(target));
    println!("backward adjustment: expired, swept from RAM; surviving Put becomes live on reopen, original UTC deadline retained");
    Ok(())
}

fn check_default_interop(dir: &Path) -> io::Result<()> {
    let db = Db::open_with_shards(dir, 4)?;
    db.insert_until(KEY, 22, Instant::now() + Duration::from_secs(600))?;
    drop(db);
    let mapping = FixedClock::new();
    let db = Db::open_with_shards_and_clock(dir, 4, mapping)?;
    assert_eq!(db.read(&KEY, |v| v.copied())?, Some(22));
    assert!(deadline(&db)?.is_some());
    db.checkpoint()?;
    drop(db);
    let db = Db::open_with_shards(dir, 4)?;
    assert_eq!(db.read(&KEY, |v| v.copied())?, Some(22));
    assert!(deadline(&db)?.is_some());
    println!("default mapping -> opt-in mapping -> checkpoint -> default mapping: value and future TTL readable");
    Ok(())
}

fn main() -> io::Result<()> {
    let root = std::env::args_os().nth(1).expect("new temporary directory");
    let root = Path::new(&root);
    std::fs::create_dir(root)?;
    let origin = UNIX_EPOCH + Duration::from_secs(2_000_000_000);
    check_restart(&root.join("journal"), origin, false)?;
    check_restart(&root.join("checkpoint"), origin, true)?;
    check_backward(&root.join("backward"), origin)?;
    check_default_interop(&root.join("interop"))?;
    Ok(())
}
