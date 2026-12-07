use nazo_state::{Change, FixedClock};
use std::{
    io,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
fn key() -> Vec<u8> {
    (0..4099).map(|n| (n % 251) as u8).collect()
}
fn value() -> Vec<u8> {
    (0..131211).map(|n| (n % 239) as u8).collect()
}
fn deadline() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(2_000_000_000) + Duration::from_nanos(123_456_789)
}
#[cfg(legacy)]
fn inspect(root: &Path, mode: &str) -> io::Result<()> {
    let clock = FixedClock::new();
    if mode == "seed" {
        let generic = nazo_state::WriteStore::<u64, String>::open_with_shards_and_clock(
            root.join("ambiguous"),
            4,
            clock,
        )?;
        generic.insert(1, String::from("\x01x"))?;
        generic.durability_barrier()?;
        let bytes = nazo_state::WriteStore::<Vec<u8>, Vec<u8>>::open_with_shards_and_clock(
            root.join("bytes"),
            4,
            clock,
        )?;
        bytes.insert_until(key(), value(), clock.to_instant(deadline()).unwrap())?;
        bytes.insert(vec![], vec![])?;
        bytes.insert(b"remove".to_vec(), b"old".to_vec())?;
        bytes.checkpoint()?;
    } else {
        let bytes = nazo_state::WriteStore::<Vec<u8>, Vec<u8>>::open_with_shards_and_clock(
            root.join("bytes"),
            4,
            clock,
        )?;
        assert_eq!(bytes.read(&key(), |v| v.cloned())?, Some(value()));
        assert_eq!(bytes.read(&vec![], |v| v.cloned())?, Some(vec![]));
        assert_eq!(bytes.read(&b"remove".to_vec(), |v| v.cloned())?, None);
        assert_eq!(
            bytes.read(&b"after".to_vec(), |v| v.cloned())?,
            Some(vec![0, 255])
        );
        bytes.update(key(), |e| {
            assert_eq!(
                clock.to_wall(e.unwrap().expires_at.unwrap()),
                Some(deadline())
            );
            (Change::Keep, ())
        })?;
    }
    Ok(())
}
#[cfg(not(legacy))]
fn inspect(root: &Path, _: &str) -> io::Result<()> {
    let clock = FixedClock::new();
    let generic =
        nazo_state::WriteStore::open_with_shards_and_clock(root.join("ambiguous"), 4, clock)?;
    assert_eq!(
        generic.read(&[2], |v| v.map(<[u8]>::to_vec))?,
        Some(vec![b'x'])
    );
    assert_eq!(
        generic.read(&1u64.to_le_bytes(), |v| v.map(<[u8]>::to_vec))?,
        None
    );
    let bytes = nazo_state::DurableStore::open_with_shards_and_clock(root.join("bytes"), 4, clock)?;
    assert_eq!(
        bytes.read(&key(), |v| v.map(<[u8]>::to_vec))?,
        Some(value())
    );
    assert_eq!(bytes.read(&[], |v| v.map(<[u8]>::to_vec))?, Some(vec![]));
    bytes.update(key(), |e| {
        assert_eq!(
            clock.to_wall(e.unwrap().expires_at.unwrap()),
            Some(deadline())
        );
        (Change::Keep, ())
    })?;
    bytes.remove(b"remove")?;
    bytes.put(b"after", &[0, 255], None)?;
    bytes.durability_barrier()?;
    Ok(())
}
fn main() -> io::Result<()> {
    let a: Vec<_> = std::env::args().collect();
    inspect(Path::new(&a[1]), &a[2])?;
    println!("{} verified", a[2]);
    Ok(())
}
