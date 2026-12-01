use super::*;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
static RUN: AtomicU64 = AtomicU64::new(0);
struct Tmp(PathBuf);
impl Tmp {
    fn new() -> Self {
        Self(std::env::temp_dir().join(format!(
            "fold-rs-{}-{}",
            std::process::id(),
            RUN.fetch_add(1, Relaxed)
        )))
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn put(s: &Store, i: usize, k: u8, v: Option<u8>) {
    s.commit(i, vec![(vec![k], v.map(|n| vec![n]))]).unwrap();
}
#[test]
fn rollover_and_retire() {
    let t = Tmp::new();
    let s = Store::open(&t.0, true).unwrap();
    put(&s, 0, 1, Some(9));
    put(&s, 1, 1, None);
    put(&s, 1, 2, Some(7));
    put(&s, 1, 2, Some(8));
    let a = s.fold().unwrap();
    assert_eq!(a.retained_deletes, 1);
    assert_eq!(s.get(&[1]).unwrap(), None);
    drop(s);
    let s = Store::open(&t.0, false).unwrap();
    assert_eq!(s.fold().unwrap().retained_deletes, 0);
    assert!(
        s.tables
            .iter()
            .all(|t| !t.lock().unwrap().contains_key([1].as_slice()))
    );
    put(&s, 0, 1, Some(3));
    drop(s);
    let s = Store::open(&t.0, false).unwrap();
    assert_eq!(s.get(&[1]).unwrap(), Some(vec![3]));
    assert_eq!(s.get(&[2]).unwrap(), Some(vec![8]));
}
#[test]
fn no_op_no_sync_and_large_dynamic_keys() {
    let t = Tmp::new();
    let s = Store::open(&t.0, true).unwrap();
    let keys = [vec![], vec![1; 7], vec![1; 8], vec![1; 9], vec![5; 65536]];
    s.commit(2, keys.iter().map(|k| (k.clone(), Some(vec![]))).collect())
        .unwrap();
    let b = s.cost();
    assert_eq!(s.fold().unwrap().rewritten, 0);
    let a = s.cost();
    assert_eq!(
        (a.write, a.file_sync, a.dir_sync),
        (b.write, b.file_sync, b.dir_sync)
    );
    assert!(a.read > b.read);
    drop(s);
    let s = Store::open(&t.0, false).unwrap();
    for k in keys {
        assert_eq!(s.get(&k).unwrap(), Some(vec![]));
    }
}
#[test]
fn damaged_frozen_source_closes_handle() {
    let t = Tmp::new();
    let s = Store::open(&t.0, true).unwrap();
    put(&s, 0, 4, Some(3));
    let p = t.0.join(lane_name(0));
    let mut raw = fs::read(&p).unwrap();
    *raw.last_mut().unwrap() ^= 1;
    fs::write(&p, &raw).unwrap();
    assert!(s.fold().is_err());
    assert!(s.commit(2, vec![(vec![6], None)]).is_err());
    drop(s);
    assert!(Store::open(&t.0, false).is_err());
    assert_eq!(fs::read(&p).unwrap(), raw);
}

#[test]
fn dynamic_multikey_short_prefixes_and_complete_bit_flips() {
    let t = Tmp::new();
    let change = |a: u8, b: u8| {
        vec![
            (b"alpha".to_vec(), Some(vec![a])),
            (b"second dynamic key".to_vec(), Some(vec![b])),
        ]
    };
    let s = Store::open(&t.0, true).unwrap();
    s.commit(0, change(1, 2)).unwrap();
    s.commit(2, change(3, 4)).unwrap();
    drop(s);
    let tail = t.0.join(lane_name(2));
    let image = fs::read(&tail).unwrap();
    for end in 0..image.len() {
        fs::write(&tail, &image[..end]).unwrap();
        let s = Store::open(&t.0, false).unwrap();
        assert_eq!(s.get(b"alpha").unwrap(), Some(vec![1]));
        assert_eq!(s.get(b"second dynamic key").unwrap(), Some(vec![2]));
        assert_eq!(fs::metadata(&tail).unwrap().len(), 0);
    }
    for n in 0..8 * image.len() {
        let mut damaged = image.clone();
        damaged[n / 8] ^= 1 << (n % 8);
        fs::write(&tail, &damaged).unwrap();
        assert!(Store::open(&t.0, false).is_err());
        assert_eq!(fs::read(&tail).unwrap(), damaged);
    }
    fs::write(&tail, &image).unwrap();
    let s = Store::open(&t.0, false).unwrap();
    assert_eq!(s.get(b"alpha").unwrap(), Some(vec![3]));
    assert_eq!(s.get(b"second dynamic key").unwrap(), Some(vec![4]));
    println!(
        "actual Rust recovery: {} short tails, {} full-length one-bit corruptions",
        image.len(),
        image.len() * 8
    );
}
