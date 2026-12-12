use super::*;
use crate::ByteStore;
thread_local! {
    static STEP: Cell<Option<(u32,u32,usize)>> = const {Cell::new(None)};
}
type Hold = (
    std::sync::mpsc::SyncSender<()>,
    std::sync::mpsc::Receiver<()>,
);
thread_local! {static HOLD: std::cell::RefCell<Option<Hold>>=const{std::cell::RefCell::new(None)};}
fn at(first: u32, later: u32) {
    STEP.set(Some((first, later, 0)));
}
pub(super) fn next() -> Option<u32> {
    let (first, later, count) = STEP.get()?;
    STEP.set(Some((first, later, count + 1)));
    if let Some((ready, resume)) = HOLD.take() {
        ready.send(()).unwrap();
        resume
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
    }
    Some((if count == 0 { first } else { later }) & 0x00ff_ffff)
}
fn reads() -> usize {
    STEP.get().unwrap().2
}
fn initialized(mode: AccessMode, size: usize, birth: u32) -> ByteStore {
    at(birth, birth);
    let db = ByteStore::new(1);
    db.configure_access(AccessConfig {
        mode,
        lfu_log_factor: 0,
        lfu_decay_minutes: 1,
    })
    .unwrap();
    db.put(b"k", &vec![22; size], None).unwrap();
    db
}
fn hit(db: &ByteStore, size: usize) {
    db.get(b"k", |v| {
        let v = v.unwrap();
        assert_eq!(v.len(), size);
        assert_eq!(v[0], 22);
    })
    .unwrap()
}
#[test]
fn ordinary_reads() {
    for mode in [
        AccessMode::Disabled,
        AccessMode::Lru,
        AccessMode::Lrm,
        AccessMode::Lfu,
    ] {
        for n in [31, 4096] {
            let db = initialized(mode, n, 0);
            at(12, 12);
            for _ in 0..64 {
                hit(&db, n);
            }
            let touches = reads();
            at(12, 12);
            let info = db.key_memory(b"k").unwrap();
            let queries = reads();
            at(12, 12);
            {
                let _peek = AccessNoTouch::enter();
                hit(&db, n);
            }
            println!(
                "mode={mode:?} size={n} get64={touches} inspect={queries} no_touch={} idle={} freq={}",
                reads(),
                info.idle_seconds,
                info.frequency
            );
            assert_eq!(reads(), 0);
            if mode == AccessMode::Lfu {
                assert_eq!(info.frequency, 69);
            }
        }
    }
}
#[test]
fn one_boundary_one_decay() {
    let mut results = Vec::new();
    for birth in [0, 0x00ff_ffff - 59] {
        for n in [31, 4096] {
            for (first, end) in [(59, 59), (60, 60), (59, 60)] {
                let db = initialized(AccessMode::Lfu, n, birth);
                assert_eq!(db.key_memory(b"k").unwrap().frequency, 5);
                at(birth + first, birth + end);
                hit(&db, n);
                let count = reads();
                at(birth + 119, birth + 119);
                hit(&db, n);
                let second = reads();
                let info = db.key_memory(b"k").unwrap();
                println!(
                    "birth={birth} size={n} access=[{first},{end}] at119={} calls={count},{second}",
                    info.frequency
                );
                results.push(info.frequency);
            }
        }
    }
    // A first GET at 59 gives 6, then 6-1+1=6. At 60 it gives 5, then 5+1=6.
    assert_eq!(results, vec![6; 12]);
}
#[test]
fn coherent_inspection() {
    let db = initialized(AccessMode::Lfu, 31, 0);
    at(59, 60);
    let info = db.key_memory(b"k").unwrap();
    let pair = (info.idle_seconds, info.frequency);
    println!("inspect=[59,60] got={pair:?} calls={}", reads());
    assert!(matches!(pair, (59, 5) | (60, 4)));
}

#[test]
fn overlapping_readers() {
    let db = initialized(AccessMode::Lfu, 31, 0);
    let (ready, paused) = std::sync::mpsc::sync_channel(0);
    let (resume, go) = std::sync::mpsc::sync_channel(0);
    let db = &db;
    let total = std::thread::scope(|s| {
        let task = s.spawn(move || {
            at(59, 60);
            HOLD.set(Some((ready, go)));
            hit(db, 31);
            reads()
        });
        paused
            .recv_timeout(std::time::Duration::from_secs(10))
            .unwrap();
        at(60, 60);
        hit(db, 31);
        resume.send(()).unwrap();
        (task.join().unwrap(), reads())
    });
    at(119, 119);
    let info = db.key_memory(b"k").unwrap();
    println!(
        "overlap at119 idle={} frequency={} access_clock_calls={total:?}",
        info.idle_seconds, info.frequency
    );
    // Either GET ordering leaves the newest access at 60. Both 6 and 7 are legal.
    assert!(info.idle_seconds == 59 && (6..=7).contains(&info.frequency));
}

#[test]
fn staged_metadata() {
    let db = initialized(AccessMode::Lfu, 4096, 0);
    let _view = AccessNoTouch::enter();
    at(59, 60);
    let info = db.read_entry(b"k", |row| {
        KeyMemory::from_entry(b"k", row.unwrap(), db.access_config())
    });
    println!(
        "staged=[59,60] got=({}, {}) calls={}",
        info.idle_seconds,
        info.frequency,
        reads()
    );
    assert!(matches!(
        (info.idle_seconds, info.frequency),
        (59, 5) | (60, 4)
    ));
}
