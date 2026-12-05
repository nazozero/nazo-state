use nazo_state::ByteStore;
use std::time::{Duration, Instant};

fn main() {
    let mut checked = 0;
    let now = Instant::now();
    let deadlines = [None, Some(now + Duration::from_secs(3600)), Some(now - Duration::from_secs(1))];
    let values = [vec![0; 3], vec![1; 64], vec![2; 4096]];
    let keys = [vec![], vec![0; 8], vec![0;16], vec![0;17], vec![255;23]];
    for rotation in 0..values.len() {
        let db=ByteStore::new(1);
        for step in 0..240 {
            let key=&keys[(step*7+step/5)%keys.len()];
            let value=&values[(step/4+rotation)%values.len()];
            let at=deadlines[(step/3)%3];
            match step%8 {
                0..=3 => db.put(key,value,at).unwrap(),
                4 => { db.expire(key,at).unwrap(); }
                5 => { db.delete(key).unwrap(); }
                6 => { db.sweep().unwrap(); }
                _ => { db.insert(key,value); }
            }
            for k in &keys {
                let borrowed=db.read(k,|v|v.is_some());
                assert_eq!(db.contains_key(k),borrowed);
                assert_eq!(db.expiration(k).is_some(),borrowed);
                checked+=1;
            }
        }
    }
    println!("OK {checked} checks of membership, borrowed visibility, and deadline presence after mixed updates, deletion, expiry, and sweep");
}
