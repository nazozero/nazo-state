// In a separate clock-control copy. A prior touch gives both records the
// first second. A stalled reader reaches the second key after a boundary.
#[test]
fn warm_key_across_elapsed_second() {
    let arm = std::env::var("H_SHAPE").unwrap();
    for birth in [107, 0x00ff_ffff] {
        for size in [31, 4096] {
            let db = initialized(AccessMode::Lru, size, birth);
            db.set(b"m", &vec![22; size]);
            at(birth, birth);
            group(&db, &[b"m", b"k"]);
            at(birth, birth + 2);
            group(&db, &[b"m", b"k"]);
            let clocks = reads();
            at(birth+2, birth+2);
            let ages = [b"m", b"k"].map(|k| db.key_memory(k).unwrap().idle_seconds);
            eprintln!("case arm={arm} birth={birth} size={size} clocks={clocks} age={ages:?}");
            if arm == "batch" {
                assert_eq!((clocks,ages),(1,[2,2]));
            } else {
                assert_eq!((clocks,ages),(2,[2,0]));
            }
        }
    }
}
