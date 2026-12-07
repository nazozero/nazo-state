//! One process seeds or verifies exactly the same directory used by a RESP service.
use nazo_state::{Change, DecimalI64, DurableStore, FixedClock, PersistentStore};
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};
use std::{env, io, path::Path};

fn run<const SYNC: bool>(phase: &str, dir: &Path, format: &str, millis: u64) -> io::Result<()> {
    if phase == "seed" && format == "extent" {
        drop(DurableStore::open_parallel_with_shards(dir, 4)?);
    }
    let clock = FixedClock::new();
    let deadline = clock
        .to_instant(UNIX_EPOCH + Duration::from_millis(millis))
        .unwrap();
    let db = Arc::new(PersistentStore::<SYNC>::open_with_shards_and_clock(
        dir, 4, clock,
    )?);
    let typed = db.typed::<str, DecimalI64>();
    if phase == "seed" {
        typed.update("counter", |prev| {
            assert!(prev.is_none());
            Ok((Change::until(DecimalI64(9999), deadline), ()))
        })?;
        typed.set("max", &DecimalI64(i64::MAX))?;
        db.put(b"invalid", b"01", None)?;
    } else {
        typed.update("counter", |entry| {
            let entry = entry.unwrap();
            assert_eq!(entry.value, 9999 + 4 * 512 - 1);
            assert_eq!(entry.expires_at, Some(deadline));
            Ok((Change::Keep, ()))
        })?;
        assert_eq!(typed.read("max", |v| v)?, Some(i64::MAX));
        assert_eq!(
            typed.read("invalid", |_| ()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(db.read(b"invalid", |v| v == Some(&b"01"[..]))?);
    }
    db.durability_barrier()
}
fn main() -> io::Result<()> {
    let a: Vec<_> = env::args().collect();
    let args = (&a[1], Path::new(&a[2]), &a[3], a[5].parse().unwrap());
    if a[4] == "sync" {
        run::<true>(args.0, args.1, args.2, args.3)
    } else {
        run::<false>(args.0, args.1, args.2, args.3)
    }
}
