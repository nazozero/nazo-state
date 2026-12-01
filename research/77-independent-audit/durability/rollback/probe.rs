use nazo_state::{DurableStore, FixedClock};
use std::env;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn main() {
    let args: Vec<String> = env::args().collect();
    let clock = FixedClock::new();
    let db = DurableStore::<Vec<u8>, Vec<u8>>::open_with_shards_and_clock(&args[2], 1, clock).unwrap();
    if args[1] == "seed" || args[1] == "seed-checkpoint" {
        let deadline = SystemTime::now() + Duration::from_millis(160);
        assert!(db.insert_until(b"k".to_vec(), b"v".to_vec(), clock.to_instant(deadline).unwrap()).unwrap().is_none());
        std::thread::sleep(Duration::from_millis(210));
        assert!(db.read(b"k".as_slice(), |v| v.is_none()).unwrap());
        let stats = db.sweep(1).unwrap();
        assert_eq!((stats.removed, db.resident_len().unwrap()), (1, 0));
        if args[1] == "seed-checkpoint" {
            db.checkpoint().unwrap();
        }
        println!("swept=1 resident=0 deadline_ns={}", deadline.duration_since(UNIX_EPOCH).unwrap().as_nanos());
    } else {
        let (visible, resident) = (db.read(b"k".as_slice(), |v| v.is_some_and(|x| x == b"v")).unwrap(), db.resident_len().unwrap());
        println!("visible={visible} resident={resident} effective_wall_s={}", SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs());
    }
}
