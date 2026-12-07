use nazo_state::{Change, DurableStore, FixedClock};
use std::env;
use std::error::Error;
use std::fs;
use std::time::{Duration, Instant, SystemTime};

// Fixture application has a complete, externally known key list.
const KEYS: [u64; 5] = [7, 1_048_583, 0, 9, u64::MAX];

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().collect();
    let clock = FixedClock::new();
    let store = DurableStore::<u64, String>::open_with_shards_and_clock(&args[2], 4, clock)?;
    match args[1].as_str() {
        "seed" => {
            store.insert(KEYS[0], String::new())?;
            let deadline = SystemTime::now() + Duration::from_secs(3600);
            store.insert_until(KEYS[1], "行\n\0".into(), clock.to_instant(deadline).unwrap())?;
            store.insert(KEYS[2], "old".into())?;
            store.remove(KEYS[2])?;
            store.insert_until(KEYS[3], "expired".into(), Instant::now() - Duration::from_secs(1))?;
            store.checkpoint()?;
            fs::write(&args[3], postcard::to_stdvec(&deadline)?)?;
        }
        "export" => {
            let mut rows = Vec::new();
            for key in KEYS {
                let row = store.update(key, |entry| {
                    let row = entry.map(|e| (
                        key, e.value.clone(), e.expires_at.map(|d| clock.to_wall(d).unwrap())
                    ));
                    (Change::Keep, row)
                })?;
                rows.extend(row);
            }
            assert_eq!(rows.len(), 2);
            fs::write(&args[3], postcard::to_stdvec(&rows)?)?;
        }
        _ => return Err("expected seed or export".into()),
    }
    Ok(())
}
