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
    let early = clock
        .to_instant(SystemTime::now() + Duration::from_secs(3600))
        .unwrap();
    let late = early + Duration::from_secs(17);
    let body = vec![0x51; 70 * 1024];
    let keys: [&[u8]; 2] = [b"a", b"b"];
    let write = |name: &str, compact: bool| -> io::Result<Vec<u8>> {
        let dir = root.join(name);
        let db = WriteStore::open_with_shards_and_clock(&dir, 2, clock)?;
        for key in keys {
            db.put(key, &body, Some(early))?;
        }
        db.checkpoint()?;
        if compact {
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
        } else {
            // Express the same commands using complete after-images. This oracle
            // needs no deadline or field deltas in either the writer or recovery.
            let mut a = body.clone();
            let mut b = body.clone();
            db.transaction(keys, |_| {
                ([Change::until(a.clone(), late), Change::set(b.clone())], ())
            })?;
            db.put(keys[0], &a, Some(early))?;
            a[65536] = 7;
            db.put(keys[0], &a, Some(early))?;
            b[9] = 8;
            db.put(keys[1], &b, None)?;
            db.put(keys[0], &a, None)?;
            a[1] = 9;
            db.put(keys[0], &a, None)?;
            db.remove(keys[1])?;
            db.put(keys[1], b"replacement", Some(early))?;
            db.put(keys[1], b"replacement", Some(late))?;
        }
        drop(db);
        let mut history = fs::read(crate::journal::fixed::snapshot(&dir, 2))?;
        let suffix = fs::read(crate::journal::fixed::wal(&dir, 2))?;
        history.extend_from_slice(&suffix[8..]);
        Ok(history)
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
    let tick = Duration::from_nanos(if cfg!(windows) { 100 } else { 1 });
    for (&a, &b) in full_ends.iter().zip(&compact_ends) {
        for at in [
            early - tick,
            early,
            early + tick,
            late - tick,
            late,
            late + tick,
        ] {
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
