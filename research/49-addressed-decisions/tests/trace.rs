//! Differential check of the actual on-disk representation against a single native map.
use local_decision::{Changes, Disk, Record, leaf_for};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::PathBuf;

struct Tmp(PathBuf);
impl Tmp {
    fn new(case: &str) -> Self {
        Self(std::env::temp_dir().join(format!("nazo-path-trace-{}-{case}", std::process::id())))
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn draw(seed: &mut u64) -> u64 {
    *seed = seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    *seed >> 32
}

#[test]
fn interleaved_local_rewrites_and_vacuum_match_reference() -> io::Result<()> {
    let dir = Tmp::new("reopen");
    let leaves = 8;
    let mut disk = Disk::create(&dir.0, leaves, 32)?;
    let keys = (0..11)
        .map(|i| vec![0xff, 0, i])
        .chain([vec![]])
        .collect::<Vec<_>>();
    let mut state: BTreeMap<Vec<u8>, Record> = BTreeMap::new();
    let mut seed = 38163;
    for step in 0_u64..300 {
        match step % 9 {
            3 | 8 => {
                disk.vacuum(1 + draw(&mut seed) as u32 % (2 * leaves - 1))?;
            }
            6 => {
                drop(disk);
                disk = Disk::open(&dir.0, leaves, 32)?;
            }
            _ => {
                let mut changes = Changes::new();
                for _ in 0..1 + draw(&mut seed) % 7 {
                    let key = keys[draw(&mut seed) as usize % keys.len()].clone();
                    let value = match draw(&mut seed) % 4 {
                        0 => (None, None),
                        1 => (Some(vec![]), Some((step, 999_999_999))),
                        _ => (Some(step.to_le_bytes().to_vec()), None),
                    };
                    changes.insert(key, value);
                }
                disk.commit(changes.clone())?;
                for (key, (value, expiry)) in changes {
                    let revision = state.get(&key).map_or(1, |r| r.revision + 1);
                    state.insert(
                        key,
                        Record {
                            revision,
                            value,
                            expiry,
                        },
                    );
                }
            }
        }
        for key in &keys {
            assert_eq!(
                disk.get(key)?.as_ref(),
                state.get(key),
                "step {step}, key {key:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn open_file_keeps_previous_bytes_until_released() -> io::Result<()> {
    let dir = Tmp::new("pinned");
    let leaves = 2;
    let mut disk = Disk::create(&dir.0, leaves, 32)?;
    let key = vec![0xfa, 8];
    let home = dir.0.join(format!("h-{}", leaf_for(&key, leaves)));
    disk.commit(Changes::from([(key.clone(), (Some(vec![7; 8192]), None))]))?;
    let expected = fs::read(&home)?;
    let mut pinned = File::open(&home)?;
    for value in 0..16 {
        disk.commit(Changes::from([(key.clone(), (Some(vec![value]), None))]))?;
    }
    let mut old = Vec::new();
    pinned.read_to_end(&mut old)?;
    assert_eq!(old, expected);
    assert_ne!(fs::read(home)?, old);
    assert_eq!(disk.get(&key)?.unwrap().value, Some(vec![15]));
    Ok(())
}
