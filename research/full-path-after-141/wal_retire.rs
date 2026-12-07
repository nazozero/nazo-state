use nazo_state::{PersistentStore, WriteStore};
use std::{
    env, fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Instant,
};

fn measure<const SYNC: bool>(dir: &Path) {
    let db = PersistentStore::<SYNC>::open_with_shards(dir, 4).unwrap();
    let temp = dir.join("checkpoint.tmp");
    let done = AtomicBool::new(false);
    let before = fs::metadata(dir.join("state.wal")).unwrap().len();
    let (cut, wait, early) = thread::scope(|s| {
        let t = s.spawn(|| {
            let start = Instant::now();
            db.checkpoint().unwrap();
            done.store(true, Ordering::Release);
            start.elapsed().as_nanos()
        });
        while !temp.exists() {
            assert!(!done.load(Ordering::Acquire), "missed preparation");
            thread::yield_now();
        }
        let start = Instant::now();
        db.put(b"writer", b"new", None).unwrap();
        let elapsed = start.elapsed().as_nanos();
        let early = !done.load(Ordering::Acquire);
        (t.join().unwrap(), elapsed, early)
    });
    db.durability_barrier().unwrap();
    println!("{before},{cut},{wait},{early}");
}
fn gate<const SYNC: bool>(dir: &Path) {
    let db = PersistentStore::<SYNC>::open_with_shards(dir, 4).unwrap();
    thread::scope(|s| {
        let first = s.spawn(|| db.checkpoint().unwrap());
        while !Path::new("reached").exists() {
            thread::yield_now();
        }
        let second = s.spawn(|| {
            fs::write("second_entered", []).unwrap();
            db.checkpoint().unwrap();
            fs::write("second_done", []).unwrap();
        });
        while !Path::new("second_entered").exists() {
            thread::yield_now();
        }
        db.replace_many_owned(vec![
            (b"writer".to_vec(), b"new".to_vec()),
            (b"extra".to_vec(), b"barrier".to_vec()),
        ])
        .unwrap();
        let removed = db.remove(0u64.to_le_bytes()).unwrap().unwrap();
        assert_eq!(removed.len(), 65536);
        db.durability_barrier().unwrap();
        fs::write("acked", []).unwrap();
        first.join().unwrap();
        second.join().unwrap();
    });
}
fn verify_gate<const SYNC: bool>(dir: &Path) {
    let db = PersistentStore::<SYNC>::open_with_shards(dir, 4).unwrap();
    db.read(b"writer", |v| assert_eq!(v.unwrap(), b"new"))
        .unwrap();
    db.read(b"extra", |v| assert_eq!(v.unwrap(), b"barrier"))
        .unwrap();
    db.read(&0u64.to_le_bytes(), |v| assert!(v.is_none()))
        .unwrap();
    for i in 1..16u64 {
        db.read(&i.to_le_bytes(), |v| {
            let v = v.unwrap();
            assert_eq!(&v[..8], &i.to_le_bytes());
            assert_eq!(v.len(), 65536);
            assert!(v[8..].iter().all(|&b| b == 135));
        })
        .unwrap();
    }
}

fn main() {
    let a: Vec<_> = env::args().collect();
    let dir = Path::new(&a[2]);
    match a[1].as_str() {
        "gate" if a[3] == "sync" => gate::<true>(dir),
        "gate" => gate::<false>(dir),
        "verify-gate" if a[3] == "sync" => verify_gate::<true>(dir),
        "verify-gate" => verify_gate::<false>(dir),
        "seed" => {
            let db = WriteStore::open_with_shards(dir, 4).unwrap();
            let mut value = vec![135; 64 << 10];
            for i in 0..a[3].parse::<usize>().unwrap() * 16 {
                value[0..8].copy_from_slice(&(i as u64).to_le_bytes());
                db.put(&(i as u64 % 16).to_le_bytes(), &value, None)
                    .unwrap();
            }
            db.durability_barrier().unwrap();
        }
        "measure" if a[3] == "sync" => measure::<true>(dir),
        "measure" => measure::<false>(dir),
        "verify" => {
            let rows = a[3].parse::<usize>().unwrap() * 16;
            let db = WriteStore::open_with_shards(dir, 4).unwrap();
            db.read(b"writer", |v| assert_eq!(v, Some(b"new".as_slice())))
                .unwrap();
            for i in 0..16 {
                db.read(&(i as u64).to_le_bytes(), |v| {
                    let v = v.unwrap();
                    assert_eq!(v.len(), 65536);
                    assert_eq!(&v[..8], &((rows - 16 + i) as u64).to_le_bytes());
                    assert!(v[8..].iter().all(|&b| b == 135));
                })
                .unwrap();
            }
        }
        _ => unreachable!(),
    }
}
