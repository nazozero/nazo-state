//! Observe the function row through the public native store between server phases.
//! Linked against each build's actual nazo_state rlib; no private service API.
use nazo_state::{AccessNoTouch, FixedClock, WriteStore};
use std::{fmt::Write, io, time::UNIX_EPOCH};

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut out, "{byte:02x}").unwrap();
    }
    out
}
fn main() -> io::Result<()> {
    let path = std::env::args_os().nth(1).ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "usage: probe NATIVE_DIRECTORY")
    })?;
    let clock = FixedClock::new();
    let store = WriteStore::open_with_shards_and_clock(
        std::path::PathBuf::from(path),
        nazo_state::default_shard_count(),
        clock,
    )?;
    let _no_touch = AccessNoTouch::enter();
    // This reserved physical row is independent of logical database/key encoding.
    let (value, expiry, no_evict) =
        store.read_entry_no_expire_at(b"\xffFN", std::time::Instant::now(), |entry| {
            let entry = entry.ok_or_else(|| io::Error::other("missing native function catalog"))?;
            let expiry = entry
                .expires_at
                .map(|at| {
                    clock
                        .to_wall(at)
                        .and_then(|wall| wall.duration_since(UNIX_EPOCH).ok())
                        .map(|duration| duration.as_millis())
                        .ok_or_else(|| io::Error::other("native deadline conversion"))
                })
                .transpose()?;
            Ok((entry.value.to_vec(), expiry, entry.no_evict))
        })??;
    println!(
        "{{\"key_hex\":\"ff464e\",\"value_hex\":\"{}\",\"expires_unix_ms\":{},\"no_evict\":{no_evict}}}",
        hex(&value),
        expiry.map_or_else(|| "null".to_owned(), |value| value.to_string())
    );
    Ok(())
}
