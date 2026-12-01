use super::*;
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;

struct Temp(PathBuf);
impl Temp {
    fn fresh() -> Self {
        static ID: AtomicUsize = AtomicUsize::new(0);
        Self(std::env::temp_dir().join(format!(
            "nazo-delta-{}-{}",
            std::process::id(),
            ID.fetch_add(1, Relaxed)
        )))
    }
    fn image(&self) -> Vec<Vec<u8>> {
        (0..LANES)
            .map(|i| fs::read(self.0.join(format!("lane-{i}"))).unwrap())
            .collect()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn verify(db: &Store, expected: &HashMap<u64, (u64, Option<Vec<u8>>)>) {
    for key in 0..24 {
        let t = db.tables[stripe(key)].lock().unwrap();
        assert_eq!(
            t.get(&key).map(|r| (r.rank, &r.value)),
            expected.get(&key).map(|(r, v)| (*r, v))
        );
    }
}
#[test]
fn mixed_transactions_marks_reopen_and_reuse_match_serial_oracle() {
    let path = Temp::fresh();
    let mut db = Store::open(&path.0, true).unwrap();
    let mut expected = HashMap::new();
    let mut rng = 7419u64;
    let mut random = || {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        rng >> 29
    };
    for step in 1u64..=512 {
        let lane = (random() % 3) as usize;
        let key = random() % 24;
        let second = (key + 1 + random() % 23) % 24;
        let mut keys = vec![key];
        if step % 3 != 0 {
            keys.push(second);
            keys.sort_unstable();
        }
        let rank = keys
            .iter()
            .filter_map(|k| expected.get(k).map(|(r, _)| *r))
            .max()
            .unwrap_or(0)
            + 1;
        let updates: Changes = keys
            .iter()
            .map(|&k| {
                let value = match random() % 5 {
                    0 => None,
                    1 => Some(vec![]),
                    _ => Some(step.to_le_bytes().to_vec()),
                };
                expected.insert(k, (rank, value.clone()));
                (k, value)
            })
            .collect();
        db.commit(lane, updates).unwrap();
        if step % 7 == 0 {
            db.trim((lane + 2) % 3).unwrap();
        }
        if step % 11 == 0 {
            db.mark(lane).unwrap();
        }
        if step % 13 == 0 {
            db.reclaim((lane + 1) % 3).unwrap();
        }
        if step % 37 == 0 {
            drop(db);
            db = Store::open(&path.0, false).unwrap();
        }
        verify(&db, &expected);
    }
    drop(db);
    verify(&Store::open(&path.0, false).unwrap(), &expected);
}

#[test]
fn arbitrary_valid_ack_rollback_matches_a_direct_independent_write_byte_for_byte() {
    let dependent = Temp::fresh();
    let direct = Temp::fresh();
    let d = Store::open(&dependent.0, true).unwrap();
    d.commit(0, vec![(1, Some(vec![1]))]).unwrap();
    let old = dependent.image()[0].clone();
    d.commit(0, vec![(1, Some(vec![2]))]).unwrap();
    d.copy_value(1, 1, 2).unwrap();
    drop(d);
    let b = Store::open(&direct.0, true).unwrap();
    b.commit(0, vec![(1, Some(vec![1]))]).unwrap();
    b.commit(1, vec![(2, Some(vec![2]))]).unwrap();
    drop(b);
    fs::write(dependent.0.join("lane-0"), &old).unwrap();
    assert_eq!(dependent.image(), direct.image());
    let d = Store::open(&dependent.0, false).unwrap();
    assert_eq!(d.get(1).unwrap(), Some(vec![1]));
    assert_eq!(d.get(2).unwrap(), Some(vec![2]));
}

#[test]
fn busy_stripe_skips_trim_and_maximum_rank_refuses_before_io() {
    let dir = Temp::fresh();
    let d = Store::open(&dir.0, true).unwrap();
    d.commit(0, vec![(1, None)]).unwrap();
    d.mark(0).unwrap();
    d.commit(0, vec![(2, Some(vec![3]))]).unwrap();
    d.commit(1, vec![(2, None)]).unwrap();
    let g = d.tables[stripe(2)].lock().unwrap();
    let before = dir.image();
    assert!(!d.trim(0).unwrap());
    assert_eq!(before, dir.image());
    drop(g);
    assert!(d.trim(0).unwrap());
    drop(d);
    fs::write(
        dir.0.join("lane-2"),
        format::encode(u64::MAX, &vec![(3, None)]).unwrap(),
    )
    .unwrap();
    let d = Store::open(&dir.0, false).unwrap();
    let before = dir.image();
    assert!(d.commit(1, vec![(3, Some(vec![0]))]).is_err());
    assert_eq!(before, dir.image());
    d.commit(1, vec![(4, None)]).unwrap();
}
