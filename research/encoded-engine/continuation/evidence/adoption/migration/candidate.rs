use nazo_state::{Change, DurableStore, FixedClock};
use std::env;
use std::error::Error;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::SystemTime;

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = env::args().collect();
    let clock = FixedClock::new();
    if args[1] == "import" {
        assert!(!Path::new(&args[2]).exists(), "fixture imports into a fresh directory");
    }
    let raw = Arc::new(DurableStore::open_with_shards_and_clock(&args[2], 4, clock)?);
    let store = Arc::clone(&raw).typed::<u64, String>();
    match args[1].as_str() {
        "import" => {
            let rows: Vec<(u64, String, Option<SystemTime>)> = postcard::from_bytes(&fs::read(&args[3])?)?;
            for (key, value, expiry) in rows {
                let expires_at = expiry.map(|d| clock.to_instant(d).unwrap());
                store.update(&key, |_| Ok((Change::Put { value, expires_at }, ())))?;
            }
            raw.checkpoint()?;
        }
        "verify" => {
            let expected: SystemTime = postcard::from_bytes(&fs::read(&args[3])?)?;
            assert!(store.read(&7, |v| v == Some(""))?);
            assert_eq!(store.ttl(&7)?, Some(None));
            let deadline = store.update(&1_048_583, |entry| {
                let e = entry.unwrap();
                assert_eq!(e.value, "行\n\0");
                Ok((Change::Keep, clock.to_wall(e.expires_at.unwrap()).unwrap()))
            })?;
            assert_eq!(deadline, expected);
            assert!(raw.read(&1_048_583u64.to_le_bytes(), |v| v == Some("行\n\0".as_bytes()))?);
            for key in [0, 9, u64::MAX] {
                assert!(!store.contains_key(&key)?);
            }
            println!("verified permanent empty, exact UTC, utf8 bytes, deleted, expired and absent");
        }
        _ => return Err("expected import or verify".into()),
    }
    Ok(())
}
