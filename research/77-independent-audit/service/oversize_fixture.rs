use nazo_state::{Change, DurableStore, FixedClock};
use std::time::{Duration, UNIX_EPOCH};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let clock = FixedClock::new();
    let db = DurableStore::<Vec<u8>, Vec<u8>>::open_with_shards_and_clock(&args[2], 64, clock).unwrap();
    let wall = UNIX_EPOCH + Duration::from_millis(2_147_483_647_123);
    let value = vec![0xa7; 524_289];
    if args[1] == "seed" {
        assert!(db.insert_until(b"big".to_vec(), value, clock.to_instant(wall).unwrap()).unwrap().is_none());
    } else {
        assert_eq!(args[1], "check");
        db.update(b"big".to_vec(), |entry| {
            let entry = entry.unwrap();
            assert_eq!(entry.value, &value);
            assert_eq!(clock.to_wall(entry.expires_at.unwrap()), Some(wall));
            (Change::Keep, ())
        }).unwrap();
    }
}
