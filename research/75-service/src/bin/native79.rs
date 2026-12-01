use nazo_state::{Change, DurableStore, FixedClock};
use std::time::{Duration, UNIX_EPOCH};
fn main() -> std::io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let clock = FixedClock::new();
    let db = DurableStore::<Vec<u8>, Vec<u8>>::open_with_shards_and_clock(&args[2], 64, clock)?;
    let target: u64 = args[3].parse().unwrap();
    let at = clock
        .to_instant(UNIX_EPOCH + Duration::from_millis(target))
        .unwrap();
    if args[1] == "seed" {
        db.insert_until(b"large".to_vec(), vec![0x5a; 512 * 1024 + 1], at)?;
        for i in 0..63 {
            db.insert_until(format!("equal:{i}").into_bytes(), b"v".to_vec(), at)?;
        }
    }
    db.update(b"large".to_vec(), |entry| {
        let entry = entry.unwrap();
        assert_eq!(entry.value.len(), 512 * 1024 + 1);
        assert!(entry.value.iter().all(|b| *b == 0x5a));
        assert_eq!(
            clock.to_wall(entry.expires_at.unwrap()),
            Some(UNIX_EPOCH + Duration::from_millis(target))
        );
        (Change::Keep, ())
    })?;
    println!("native value and exact deadline verified");
    Ok(())
}
