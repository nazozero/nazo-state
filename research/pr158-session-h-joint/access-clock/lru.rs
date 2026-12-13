// Appended to H's existing controlled access clock; no timers in the product.
#[test]
fn lru_readers_never_undo_a_newer_touch() {
    let mut ages = Vec::new();
    for birth in [0, 0x00ff_ffff - 59] {
        for n in [31, 4096] {
            let db = initialized(AccessMode::Lru, n, birth);
            let (ready, paused) = std::sync::mpsc::sync_channel(0);
            let (resume, go) = std::sync::mpsc::sync_channel(0);
            let db = &db;
            let mut mid = None;
            let clocks = std::thread::scope(|scope| {
                let first = scope.spawn(move || {
                    at(birth+59, birth+60);
                    HOLD.set(Some((ready, go)));
                    hit(db, n);
                    reads()
                });
                paused.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
                at(birth+60,birth+60);
                hit(db, n);
                let second=reads();
                mid = Some(db.key_memory(b"k").unwrap().idle_seconds);
                resume.send(()).unwrap();
                (first.join().unwrap(), second)
            });
            at(birth+60, birth+60);
            let after = db.key_memory(b"k").unwrap().idle_seconds;
            println!("LRU birth={birth} bytes={n} idle_before_resume={mid:?} idle_after={after} clocks={clocks:?}");
            ages.push((mid,after));
        }
    }
    assert_eq!(ages, vec![(Some(0),0);4]);
}
