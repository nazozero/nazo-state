use super::*;
use crate::ByteStore;
use std::time::Duration;

#[test]
fn table_clocks_stay_lazy_share_cache_and_honor_supplied_time() {
    let store = ByteStore::new(1);
    store.set(b"permanent", b"value");
    store.set(b"dated", b"value");
    let at = Instant::now();
    let deadline = at - Duration::from_secs(1);
    assert!(store.expire(b"dated", Some(deadline)).unwrap());
    let table = store.shards[0].table.read();
    let permanent = store.write_route(b"permanent").0;
    let dated = store.write_route(b"dated").0;
    let missing = store.write_route(b"missing").0;
    let mut cache = None;

    assert_eq!(
        table.read_at(permanent, b"permanent", cached(&mut cache)),
        Some(b"value".as_slice())
    );
    assert_eq!(cache, None);
    assert_eq!(table.read_at(missing, b"missing", cached(&mut cache)), None);
    assert_eq!(cache, None);

    // A prepare callback can supply a time that predates the wall clock.
    // Its retained, physically expired row remains live in that snapshot.
    let supplied = deadline - Duration::from_secs(1);
    cache = Some(supplied);
    assert_eq!(
        table.read_at(dated, b"dated", cached(&mut cache)),
        Some(b"value".as_slice())
    );
    assert_eq!(cache, Some(supplied));
    assert!(
        table
            .locate(dated, b"dated", fixed(&supplied))
            .unwrap()
            .1
            .is_some()
    );
    assert!(
        table
            .locate(dated, b"dated", fixed(&at))
            .unwrap()
            .1
            .is_none()
    );

    cache = None;
    assert_eq!(table.read_at(dated, b"dated", cached(&mut cache)), None);
    let first = cache.expect("a dated row requests the snapshot time");
    assert!(first >= at);
    for _ in 0..3 {
        assert_eq!(table.read_at(dated, b"dated", cached(&mut cache)), None);
        assert_eq!(cache, Some(first));
    }
    assert_eq!(
        table
            .physical_entry(table.find(dated, b"dated").unwrap())
            .value,
        b"value"
    );
}
