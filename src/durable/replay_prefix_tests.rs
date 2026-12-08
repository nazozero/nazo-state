use super::*;
use std::fs;

fn ends(wal: &[u8]) -> Vec<usize> {
    let mut ends = vec![8];
    while *ends.last().unwrap() < wal.len() {
        let at = *ends.last().unwrap();
        let n = u64::from_le_bytes(wal[at..at + 8].try_into().unwrap());
        ends.push(at + 20 + n as usize);
    }
    ends
}

#[test]
fn compact_and_full_images_agree_at_every_command_and_expiry_boundary() -> io::Result<()> {
    let root = std::env::temp_dir().join(format!("nazo-expiry-prefixes-{}", std::process::id()));
    let clock = crate::FixedClock::new();
    let early = Instant::now() + Duration::from_secs(3600);
    let late = early + Duration::from_secs(17);
    let body = vec![0x51; 70 * 1024];
    let keys: [&[u8]; 2] = [b"a", b"b"];
    let write = |name: &str, compact: bool| -> io::Result<Vec<u8>> {
        let dir = root.join(name);
        let db = WriteStore::open_with_shards_and_clock(&dir, 2, clock)?;
        let db = if compact { db.with_compact_wal() } else { db };
        for key in keys {
            db.put(key, &body, Some(early))?;
        }
        db.checkpoint()?;
        db.ordered_batch(&keys, |batch| {
            batch.expire(0, Some(late))?;
            batch.expire(1, None)?;
            batch.finish_command()?;
            batch.expire(0, Some(early))?;
            batch.finish_command()
        })?;
        db.edit_field(keys[0], 65536, |f: &mut [u8; 1]| {
            f[0] = 7;
            Ok(())
        })?;
        db.edit_field(keys[1], 9, |f: &mut [u8; 1]| {
            f[0] = 8;
            Ok(())
        })?;
        db.set_expiration(keys[0], None)?;
        db.edit_field(keys[0], 1, |f: &mut [u8; 1]| {
            f[0] = 9;
            Ok(())
        })?;
        db.remove(keys[1])?;
        db.put(keys[1], b"replacement", Some(early))?;
        db.set_expiration(keys[1], Some(late))?;
        drop(db);
        fs::read(dir.join("state.wal"))
    };
    let full = write("full", false)?;
    let compact = write("compact", true)?;
    let full_ends = ends(&full);
    let compact_ends = ends(&compact);
    assert_eq!(full_ends.len(), compact_ends.len());
    assert!(compact.len() < full.len());
    let dir = root.join("prefix");
    fs::create_dir(&dir)?;
    let mono = late + Duration::from_secs(3600);
    let ns = Duration::from_nanos(1);
    for (&a, &b) in full_ends.iter().zip(&compact_ends) {
        for at in [early - ns, early, early + ns, late - ns, late, late + ns] {
            let wall = clock.to_wall(at).unwrap();
            let snapshot = |bytes: &[u8]| -> io::Result<_> {
                fs::write(dir.join("state.wal"), bytes)?;
                let db = WriteStore::open_at::<false>(&dir, 2, wall, mono, false, None)?;
                Ok(keys.map(|key| {
                    db.inner
                        .update(key, |row| {
                            (Change::Keep, row.map(|e| (e.value.to_vec(), e.expires_at)))
                        })
                        .unwrap()
                }))
            };
            assert_eq!(snapshot(&full[..a])?, snapshot(&compact[..b])?);
        }
    }
    fs::remove_dir_all(root)
}
