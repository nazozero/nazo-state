//! Read raw native images between server phases. This is a correctness probe,
//! linked to each build's actual nazo_state rlib, never a benchmark substitute.
use nazo_state::{AccessNoTouch, DatabaseId, FixedClock, WriteStore};
use std::{fmt::Write, io, time::UNIX_EPOCH};

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut out, "{byte:02x}").unwrap();
    }
    out
}

pub fn observe(write_type: impl Fn(&mut String, &str) -> io::Result<()>) -> io::Result<()> {
    let mut args = std::env::args_os().skip(1);
    let path = args.next().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "usage: probe NATIVE_DIRECTORY KEY...",
        )
    })?;
    let keys: Vec<_> = args.collect();
    if keys.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "no keys requested",
        ));
    }
    let clock = FixedClock::new();
    // Write and Sync use the same native representation. This probe performs
    // no mutation, checkpoint or publication, and the server is already closed.
    let store = WriteStore::open_with_shards_and_clock(
        std::path::PathBuf::from(path),
        nazo_state::default_shard_count(),
        clock,
    )?;
    let _no_touch = AccessNoTouch::enter();
    let at = std::time::Instant::now();
    let mut out = String::from("{\"rows\":[");
    for (index, key) in keys.iter().enumerate() {
        let key = key.as_encoded_bytes();
        DatabaseId(0).with_key(key, |physical| {
                store.read_entry_no_expire_at(physical, at, |entry| {
                    let entry = entry.ok_or_else(|| io::Error::other("missing native value"))?;
                    let native_type = nazo_state::native::value_type(entry.value)?;
                    let expiry = entry
                        .expires_at
                        .map(|deadline| {
                            clock
                                .to_wall(deadline)
                                .and_then(|wall| wall.duration_since(UNIX_EPOCH).ok())
                                .map(|duration| duration.as_millis())
                                .ok_or_else(|| io::Error::other("native deadline conversion"))
                        })
                        .transpose()?;
                    if index != 0 {
                        out.push(',');
                    }
                    write!(
                        &mut out,
                        "{{\"key_hex\":\"{}\",\"value_hex\":\"{}\",\"expires_unix_ms\":{},\"no_evict\":{}",
                        hex(key),hex(entry.value),
                        expiry.map_or_else(|| "null".to_owned(), |value| value.to_string()),entry.no_evict,
                    ).unwrap();
                    write_type(&mut out,native_type)?;
                    out.push('}');
                    Ok::<_,io::Error>(())
                })
            })??;
    }
    out.push_str("]}");
    println!("{out}");
    Ok(())
}
