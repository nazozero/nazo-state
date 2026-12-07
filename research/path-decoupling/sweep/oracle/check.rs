use nazo_state::ByteStore;
use std::time::{Duration, Instant};

fn run(width: usize, short_slot: usize, expect_skip: bool) {
    let db = ByteStore::new(1);
    let value = vec![42; width];
    for key in 0..4096u32 {
        db.set(&key.to_be_bytes(), &value);
    }
    let now = Instant::now();
    let past = now - Duration::from_secs(1);
    let soon = now + Duration::from_millis(90);
    let later = now + Duration::from_secs(3600);
    let mut rows = Vec::new();
    for n in 0..7 {
        let key = (n as u32).to_be_bytes();
        let at = if n == short_slot { soon } else { later };
        db.put(&key, &value, Some(at)).unwrap();
        rows.push((key, at));
    }
    // Leave a free arena hole, before/after the earliest as short_slot moves.
    db.set(&rows[3].0, &value);
    db.put(b"stale", &value, Some(past)).unwrap();
    db.set(b"stale", &value);
    // Force departures from heap and long bank in the same sweep.
    db.put(b"heap", &[9; 4096], Some(past)).unwrap();
    db.put(b"long-key-for-an-independent-physical-bank", b"x", Some(past)).unwrap();
    let stale = db.sweep_budget(1);
    assert_eq!(stale.removed, 2);
    // A new wide key with an expiry enters the heap bank and stays there after SET.
    if expect_skip { assert_eq!(stale.examined, 2 + usize::from(width == 84)); }
    assert_eq!(db.resident_len(), 4097);
    assert!(Instant::now() < soon);
    std::thread::sleep(soon.saturating_duration_since(Instant::now()) + Duration::from_millis(3));
    // No intervening reads, writes or expiry scheduling before this observation.
    let due = db.sweep_budget(1);
    assert_eq!(due.removed, 1);
    assert_eq!(db.resident_len(), 4096);
    for (n, (key, at)) in rows.iter().enumerate() {
        if n == short_slot {
            assert_eq!(db.get_owned(key), None);
        } else {
            assert_eq!(db.get_owned(key).as_deref(), Some(value.as_slice()));
            assert_eq!(db.expiration(key), Some(if n == 3 {None} else {Some(*at)}));
        }
    }
    assert_eq!(db.sweep_budget(1).examined, 0);
    println!("width={width} earliest_slot={short_slot} stale_examined={} due_examined={}", stale.examined, due.examined);
}
fn main() {
    let expect_skip = std::env::args().any(|a| a == "--expect-skip");
    for width in [1, 84] {
        for short_slot in [0, 2, 6] {
            run(width, short_slot, expect_skip);
        }
    }
}
