// Linux real file-size failure at byte 23 of a frame, across its 20-byte header.
use nazo_state::PersistentStore;
use std::path::Path;

#[repr(C)]
#[derive(Clone, Copy)]
struct Limit { current: u64, maximum: u64 }
unsafe extern "C" {
    fn getrlimit(resource: i32, limit: *mut Limit) -> i32;
    fn setrlimit(resource: i32, limit: *const Limit) -> i32;
    fn signal(number: i32, handler: usize) -> usize;
}
fn run<const SYNC: bool>(path: &Path, checkpoint: bool) {
    let store = PersistentStore::<u64, Vec<u8>, SYNC>::open(path).unwrap();
    store.insert(1, vec![7; 128]).unwrap();
    store.durability_barrier().unwrap();
    let wal = path.join("state.wal");
    let before = std::fs::read(&wal).unwrap();
    let mut original = Limit { current: 0, maximum: 0 };
    unsafe {
        assert_eq!(getrlimit(1, &mut original), 0);
        signal(25, 1); // Ignore SIGXFSZ; observe real kernel EFBIG instead.
        let limit = Limit { current: if checkpoint { 31 } else { before.len() as u64 + 23 }, ..original };
        assert_eq!(setrlimit(1, &limit), 0);
    }
    let failed = if checkpoint { store.checkpoint().is_err() }
                 else { store.insert(2, vec![9; 128]).is_err() };
    unsafe { assert_eq!(setrlimit(1, &original), 0); }
    assert!(failed);
    assert!(store.read(&1, |_| ()).is_err());
    assert!(store.durability_barrier().is_err());
    assert!(store.insert(3, vec![4; 128]).is_err());
    assert!(store.checkpoint().is_err());
    if checkpoint {
        assert_eq!(std::fs::read(&wal).unwrap(), before);
        assert_eq!(std::fs::metadata(path.join("checkpoint.tmp")).unwrap().len(), 31);
    } else {
        assert_eq!(std::fs::metadata(&wal).unwrap().len(), before.len() as u64 + 23);
    }
    drop(store);
    let reopened = PersistentStore::<u64, Vec<u8>, SYNC>::open(path).unwrap();
    assert_eq!(reopened.read(&1, |v| v.cloned()).unwrap(), Some(vec![7; 128]));
    assert!(reopened.read(&2, |v| v.is_none()).unwrap());
    assert!(reopened.read(&3, |v| v.is_none()).unwrap());
    reopened.insert(3, vec![4; 128]).unwrap();
    reopened.durability_barrier().unwrap();
    reopened.checkpoint().unwrap();
    drop(reopened);
    let final_store = PersistentStore::<u64, Vec<u8>, SYNC>::open(path).unwrap();
    assert_eq!(final_store.read(&3, |v| v.cloned()).unwrap(), Some(vec![4; 128]));
    println!("PASS sync={SYNC} checkpoint={checkpoint}");
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    if args[1] == "sync" { run::<true>(Path::new(&args[2]), false); }
    else { run::<false>(Path::new(&args[2]), args[1] == "checkpoint"); }
}
