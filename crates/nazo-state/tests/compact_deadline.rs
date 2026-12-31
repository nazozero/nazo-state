#![cfg(feature = "fixed-clock")]

use nazo_state::{Change, FixedClock, WriteStore};
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};

#[path = "support/directory.rs"]
mod directory;
use directory::Directory;

fn frame_tags(dir: &Path) -> Vec<u8> {
    let mut bytes = fs::read(dir.join("state.wal")).unwrap();
    if bytes.starts_with(b"NZSTFIX1") {
        bytes = fs::read(dir.join(".nazo-fixed/snapshot-2")).unwrap();
    }
    assert_eq!(&bytes[..8], b"NZSTLOG1");
    let mut rest = &bytes[8..];
    let mut tags = Vec::new();
    while !rest.is_empty() {
        let length = u64::from_le_bytes(rest[..8].try_into().unwrap()) as usize;
        let (frame, next) = rest.split_at(20 + length);
        assert_eq!(frame[20], 1);
        tags.push(frame[21]);
        rest = next;
    }
    tags
}

#[test]
fn compact_expiration_uses_only_proven_predecessors() {
    let dir = Directory::new();
    let key = b"same";
    let body = vec![37; 8192];
    let soon = Instant::now() + Duration::from_secs(3600);
    let later = soon + Duration::from_secs(3600);
    {
        let store = WriteStore::open_with_shards_and_clock(&dir.0, 1, FixedClock::new()).unwrap();
        store.put(key, &body, None).unwrap();
        store.set_expiration(key, Some(later)).unwrap();
        store.set_expiration(key, Some(soon)).unwrap();
        store.set_expiration(key, Some(later)).unwrap();
        store.set_expiration(key, None).unwrap();
        assert_eq!(frame_tags(&dir.0), [0, 2, 2, 5, 5]);
    }
    {
        let store = WriteStore::open_with_shards(&dir.0, 1).unwrap();
        assert!(store.read(key, |v| v == Some(&body[..])).unwrap());
        store.set_expiration(key, Some(later)).unwrap();
        store.set_expiration(key, Some(soon)).unwrap();
        // The default opener now keeps one exact clock mapping. Its second
        // deadline shortens the persisted predecessor under that same mapping.
        assert_eq!(&frame_tags(&dir.0)[5..], [2, 2]);
        store.checkpoint().unwrap();
        assert_eq!(frame_tags(&dir.0), [0]);
    }
    let store = WriteStore::open_with_shards(&dir.0, 1).unwrap();
    assert!(store.read(key, |v| v == Some(&body[..])).unwrap());
    store
        .read_entry(key, |row| assert_eq!(row.unwrap().expires_at, Some(soon)))
        .unwrap();
}

#[test]
fn ordered_expiration_never_refers_to_an_unlogged_replacement() {
    let dir = Directory::new();
    let key = b"row";
    let at = Instant::now() + Duration::from_secs(3600);
    {
        let store = WriteStore::open_with_shards_and_clock(&dir.0, 1, FixedClock::new()).unwrap();
        store.put(key, b"old", None).unwrap();
        store
            .ordered_batch(&[key], |b| {
                b.set(0, Change::set(b"new".to_vec()))?;
                b.expire(0, Some(at))?;
                b.finish_command()?;
                b.expire(0, Some(at))?;
                b.finish_command()?;
                b.expire(0, Some(at))?;
                b.set(0, Change::set(b"final".to_vec()))?;
                b.finish_command()
            })
            .unwrap();
        assert_eq!(frame_tags(&dir.0), [0, 0, 2, 0]);
    }
    let store = WriteStore::open_with_shards(&dir.0, 1).unwrap();
    assert!(store.read(key, |v| v == Some(b"final")).unwrap());
    assert_eq!(store.ttl(key).unwrap(), Some(None));
}

#[test]
fn compact_staging_counts_live_owned_capacities_across_commands() {
    let d = Directory::new();
    let db = WriteStore::open_with_shards(&d.0, 1).unwrap();
    let large = vec![5; 384 * 1024];
    let at = Instant::now() + Duration::from_secs(3600);
    db.put(b"large", &large, None).unwrap();
    db.ordered_batch(&[b"small", b"large"], |b| {
        b.set(0, Change::set(vec![1]))?;
        b.finish_command()?;
        b.expire(1, Some(at))?;
        b.finish_command()?;
        assert!(b.staged_bytes() < 1024);
        assert!(b.staged_working_bytes() < 1024);
        let mut tiny = Vec::with_capacity(large.len());
        tiny.push(9);
        b.set(1, Change::set(tiny))?;
        b.finish_command()?;
        assert!(b.staged_working_bytes() >= large.len());
        b.set(1, Change::Delete)?;
        b.finish_command()?;
        assert!(b.staged_working_bytes() < 1024);
        Ok(())
    })
    .unwrap();
}

#[test]
fn wide_group_renews_every_key_without_staging_its_body() {
    let d = Directory::new();
    let db = WriteStore::open_with_shards_and_clock(&d.0, 8, FixedClock::new()).unwrap();
    let old_at = Instant::now() + Duration::from_secs(3600);
    let new_at = old_at + Duration::from_secs(3600);
    let keys: Vec<_> = (0..nazo_state::MAX_WRITE_KEYS)
        .map(|i| format!("key-{i}"))
        .collect();
    let keys: Vec<_> = keys.iter().map(|k| k.as_bytes()).collect();
    let body = vec![0x69; 16 * 1024];
    for key in &keys {
        db.put(key, &body, Some(old_at)).unwrap();
    }
    let before = fs::metadata(d.0.join("state.wal")).unwrap().len();
    db.ordered_batch(&keys, |b| {
        for index in 0..keys.len() {
            b.expire(index, (index % 2 == 0).then_some(new_at))?;
            b.finish_command()?;
        }
        assert!(b.staged_bytes() < 4096);
        assert_eq!(b.staged_bytes(), b.staged_working_bytes());
        Ok(())
    })
    .unwrap();
    let tags = frame_tags(&d.0);
    assert!(tags[keys.len()..].iter().all(|tag| *tag == 5));
    assert_eq!(tags.len(), keys.len() * 2);
    assert!(fs::metadata(d.0.join("state.wal")).unwrap().len() - before < 8192);
    // Within one command a changed body needs a full image even if its final deadline extends.
    db.ordered_batch(&[keys[0]], |b| {
        b.set(0, Change::until(vec![0x87; 48], old_at))?;
        b.expire(0, Some(new_at))?;
        b.finish_command()
    })
    .unwrap();
    assert!(
        db.set_expiration(keys[1], Some(Instant::now() - Duration::from_secs(1)))
            .unwrap()
    );
    assert_eq!(&frame_tags(&d.0)[keys.len() * 2..], [0, 1]);
}

#[test]
fn repeated_deadlines_use_one_renewal_and_count_both_retained_buffers() {
    let d = Directory::new();
    let body = vec![0x42; 256 * 1024];
    let start = Instant::now() + Duration::from_secs(3600);
    let end = start + Duration::from_secs(3600);
    let db = WriteStore::open_with_shards(&d.0, 1).unwrap();
    db.put(b"large", &body, Some(start)).unwrap();
    db.ordered_batch(&[b"large", b"copy"], |batch| {
        batch.expire(0, Some(end + Duration::from_secs(10)))?;
        batch.expire(0, Some(end))?;
        batch.finish_command()?;
        assert!(batch.staged_working_bytes() < 1024);
        batch.set(1, Change::set(body.clone()))?;
        batch.expire(1, Some(end))?;
        batch.finish_command()?;
        assert!(batch.staged_bytes() >= body.len());
        assert_eq!(
            batch.staged_working_bytes(),
            batch.staged_bytes() + body.len()
        );
        Ok(())
    })
    .unwrap();
    drop(db);
    let db = WriteStore::open_with_shards(&d.0, 1).unwrap();
    for key in [b"large".as_slice(), b"copy"] {
        db.read(key, |bytes| assert_eq!(bytes, Some(body.as_slice())))
            .unwrap();
        assert!(db.ttl(key).unwrap().unwrap().unwrap() > Duration::from_secs(3600));
    }
}
