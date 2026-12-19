use super::*;
use crate::rdb::length;

#[test]
fn fractional_setting_and_centroids_survive_import_and_continued_updates() {
    let mut centroids = Vec::new();
    for (mean, count) in [(-2.5f64, 3u64), (1.25, 7), (8.5, 2)] {
        centroids.extend(mean.to_le_bytes());
        centroids.extend(count.to_le_bytes());
    }
    let digest = Digest::from_parts(2.5, -3., 9., 4, Cow::Owned(centroids)).unwrap();
    let native = Sketch::Digest(digest).encode().unwrap();
    let mut encoded = Vec::new();
    save(&native, &mut encoded).unwrap();
    let mut input = &encoded[1..];
    let id = length(&mut input).unwrap() as u64;
    let restored = load(id, &mut input, &mut (1 << 20)).unwrap();
    assert!(input.is_empty());
    assert_eq!(native, restored);
    let Sketch::Digest(mut original) = Sketch::open(&native).unwrap() else {
        panic!()
    };
    let Sketch::Digest(mut copy) = Sketch::open(&restored).unwrap() else {
        panic!()
    };
    for value in -50..100 {
        original.add(f64::from(value), 1).unwrap();
        copy.add(f64::from(value), 1).unwrap();
    }
    original.compress();
    copy.compress();
    assert_eq!(original.centroids(), copy.centroids());
    assert_eq!(original.compressions, copy.compressions);
    assert_eq!(copy.compression_value(), 2.5);
}

#[test]
fn direct_snapshot_compression_preserves_lifetime_and_watch() -> io::Result<()> {
    use nazo_state::{
        ByteStore, Change,
        native::{Native, NativeBackend},
    };
    use std::time::{Duration, Instant};

    let store = ByteStore::new(2);
    let mut digest = Digest::new(7)?;
    for value in 0..13 {
        digest.add(f64::from(value), 1)?;
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    store.put(b"digest", &Sketch::Digest(digest).encode()?, Some(deadline))?;
    let watches = store.watch_keys(&[b"digest"])?;
    let native = Native::new(&store);
    let snapshot = native.snapshot_read(b"digest", |value| Ok(value.unwrap().to_vec()))?;
    let Sketch::Digest(digest) = Sketch::open(&snapshot)? else {
        panic!()
    };
    assert_eq!(digest.unmerged_weight, 0);
    assert_eq!(digest.compressions, 1);
    assert_eq!(digest.size(), 13);
    assert_eq!(
        native.snapshot_read(b"digest", |value| Ok(value.unwrap().to_vec()))?,
        snapshot
    );
    assert!(watches[0].unchanged_at(Instant::now()));
    assert_eq!(
        store.native_update(b"digest", |entry| (Change::Keep, entry.unwrap().expires_at))?,
        Some(deadline)
    );
    store.put(b"plain", b"bytes", None)?;
    assert_eq!(
        native.snapshot_read(b"plain", |value| Ok(value.unwrap().to_vec()))?,
        b"bytes"
    );
    assert!(native.snapshot_read(b"missing", |value| Ok(value.is_none()))?);
    Ok(())
}
