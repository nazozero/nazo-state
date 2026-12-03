use nazo_migrate_native::{Result, open_snapshot};
use nazo_state::{Change, FixedClock, PersistentStore, WriteStore};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{self, Read},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Rows = BTreeMap<Vec<u8>, (Vec<u8>, Option<u64>)>;
fn decode(s: &str, limit: usize) -> Result<Vec<u8>> {
    if s.len() > 2 * limit || !s.len().is_multiple_of(2) || !s.is_ascii() {
        return Err("invalid hex size".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| Ok(u8::from_str_radix(&s[i..i + 2], 16)?))
        .collect()
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
fn input() -> Result<String> {
    let mut text = String::new();
    io::stdin().take(150001).read_to_string(&mut text)?;
    if text.len() > 150000 {
        return Err("input limit".into());
    }
    Ok(text)
}
fn rows(text: &str) -> Result<Rows> {
    let mut rows = Rows::new();
    let mut bytes = 0;
    for line in text.lines() {
        let fields: Vec<_> = line.split('\t').collect();
        if fields.len() != 3 {
            return Err("invalid row".into());
        }
        let key = decode(fields[0], 128)?;
        let value = decode(fields[1], 4096)?;
        bytes += key.len() + value.len();
        let deadline = if fields[2] == "-" {
            None
        } else {
            Some(fields[2].parse::<u64>()?)
        };
        if deadline.is_some_and(|t| t == 0 || t > i64::MAX as u64)
            || bytes > 65536
            || rows.len() >= 32
            || rows.insert(key, (value, deadline)).is_some()
        {
            return Err("deadline, limit or duplicate".into());
        }
    }
    Ok(rows)
}
fn read_nazo(path: &Path, text: &str) -> Result<Rows> {
    if !path.join("state.wal").is_file() {
        return Err("missing source WAL".into());
    }
    let keys: BTreeSet<_> = text
        .lines()
        .map(|s| decode(s, 128))
        .collect::<Result<_>>()?;
    if keys.len() != text.lines().count() || keys.len() > 32 {
        return Err("invalid domain".into());
    }
    let clock = FixedClock::new();
    let db = WriteStore::<Vec<u8>, Vec<u8>>::open_with_shards_and_clock(path, 64, clock)?;
    db.sync()?;
    db.sweep(64)?;
    let count = db.resident_len()?;
    let mut out = Rows::new();
    let mut bytes = 0;
    for key in keys {
        let remaining = 65536usize.saturating_sub(bytes + key.len());
        let row = db.update(key.clone(), |e| {
            (
                Change::Keep,
                e.map(|r| -> Result<_> {
                    if r.value.len() > 4096 || r.value.len() > remaining {
                        return Err("value budget".into());
                    }
                    let expiry = r
                        .expires_at
                        .map(|t| -> Result<u64> {
                            let time = clock
                                .to_wall(t)
                                .ok_or("deadline range")?
                                .duration_since(UNIX_EPOCH)?;
                            if time.subsec_nanos() % 1_000_000 != 0 {
                                return Err("non-ms deadline".into());
                            }
                            Ok(time.as_millis().try_into()?)
                        })
                        .transpose()?;
                    Ok((r.value.clone(), expiry))
                })
                .transpose(),
            )
        })??;
        if let Some((value, expiry)) = row {
            bytes += key.len() + value.len();
            out.insert(key, (value, expiry));
        }
    }
    if out.len() != count || count != db.resident_len()? {
        return Err("unlisted resident or expiry during verification".into());
    }
    Ok(out)
}
fn put_nazo<const SYNC: bool>(
    db: &PersistentStore<Vec<u8>, Vec<u8>, SYNC>,
    clock: FixedClock,
    rows: Rows,
) -> Result<()> {
    for (key, (value, expiry)) in rows {
        if let Some(ms) = expiry {
            let wall = UNIX_EPOCH
                .checked_add(Duration::from_millis(ms))
                .ok_or("deadline range")?;
            if wall <= SystemTime::now() {
                continue;
            }
            db.insert_until(key, value, clock.to_instant(wall).ok_or("clock range")?)?;
        } else {
            db.insert(key, value)?;
        }
    }
    Ok(())
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    if args.len() != 4 {
        return Err("usage: helper read|write write|sync|kevy DIRECTORY".into());
    }
    let (action, kind, path) = (args[1].as_str(), args[2].as_str(), Path::new(&args[3]));
    let text = input()?;
    if action == "write" {
        // An existing directory, even if empty, is never an import destination.
        fs::create_dir(path)?;
        let rows = rows(&text)?;
        let clock = FixedClock::new();
        match kind {
            "write" => {
                let db = WriteStore::open_with_shards_and_clock(path, 64, clock)?;
                put_nazo(&db, clock, rows)?;
                db.written_prefix()?.sync()?;
            }
            "sync" => {
                let db =
                    PersistentStore::<_, _, true>::open_with_shards_and_clock(path, 64, clock)?;
                put_nazo(&db, clock, rows)?;
            }
            "kevy" => {
                let db = open_snapshot(path)?;
                for (k, (v, t)) in rows {
                    if t.is_some() {
                        return Err("Kevy permanent values only".into());
                    }
                    if !db.set(&k, &v)? {
                        return Err("set refused".into());
                    }
                }
                if !db.save_snapshot()? {
                    return Err("snapshot unavailable".into());
                }
            }
            _ => return Err("unsupported reliability".into()),
        }
    } else if action == "read" {
        let out = match kind {
            "sync" | "write" => read_nazo(path, &text)?,
            "kevy" => {
                let db = open_snapshot(path)?;
                let view = db.snapshot();
                if view.len() > 32 {
                    return Err("key count limit".into());
                }
                let mut out = Rows::new();
                let mut bytes = 0;
                for e in view.keys_prefix(b"") {
                    if e.ttl_ms.is_some() || db.type_of(&e.key) != "string" {
                        return Err("Kevy requires permanent strings".into());
                    }
                    let v = db.get(&e.key)?.ok_or("missing snapshot value")?;
                    bytes += e.key.len() + v.len();
                    if e.key.len() > 128 || v.len() > 4096 || bytes > 65536 {
                        return Err("byte limit".into());
                    }
                    out.insert(e.key, (v, None));
                }
                out
            }
            _ => return Err("unsupported reliability".into()),
        };
        for (k, (v, t)) in out {
            println!(
                "{}\t{}\t{}",
                hex(&k),
                hex(&v),
                t.map_or("-".into(), |n| n.to_string())
            );
        }
    } else {
        return Err("unknown action".into());
    }
    Ok(())
}
