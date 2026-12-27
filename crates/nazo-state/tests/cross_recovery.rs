#![cfg(feature = "persistence")]
//! The platform job runs each phase in a separate process over the same directory.
use nazo_state::{DurableStore, PersistentStore, WriteStore, native::Native};
use std::{
    fs, io,
    path::Path,
    time::{Duration, Instant},
};

fn verify<const SYNC: bool>(store: &PersistentStore<SYNC>, updated: bool) -> io::Result<()> {
    let db = Native::new(store);
    assert!(store.read(b"blob", |v| v == Some(&vec![0xa5; 131073][..]))?);
    assert!(store.read_entry(b"ttl", |row| {
        row.is_some_and(|e| e.expires_at.is_some_and(|t| t > Instant::now()))
    })?);
    assert_eq!(db.xlen(b"events")?, 1);
    assert_eq!(
        db.xpending(b"events", b"group")?.count,
        usize::from(!updated)
    );
    let rows = db.lrange(b"list", 0, -1)?;
    assert_eq!(rows.len(), 512);
    assert_eq!(rows[130], if updated { b"new" } else { b"old" });
    assert_eq!(rows[0], b"v");
    assert_eq!(rows[511], b"v");
    assert_eq!(store.read(b"gone", |v| v.is_none())?, updated);
    Ok(())
}

fn phase(dir: &Path, action: &str) -> io::Result<()> {
    match action {
        "write" | "write-exit" => {
            let store = WriteStore::open_with_shards(dir, 4)?;
            store.put(b"blob", &vec![0xa5; 131073], None)?;
            store.put(
                b"ttl",
                b"live",
                Some(Instant::now() + Duration::from_secs(3600)),
            )?;
            store.put(b"gone", b"delete me", None)?;
            let db = Native::new(&store);
            db.rpush(b"list", &[b"v" as &[u8]; 514])?;
            db.lset(b"list", 16, b"remove")?;
            db.lset(b"list", 270, b"remove")?;
            assert_eq!(db.lrem(b"list", 0, b"remove")?, 2);
            db.lset(b"list", 130, b"old")?;
            db.xadd(b"events", b"9007199254740993-1", &[(b"f", b"v")])?;
            db.xgroup_create(b"events", b"group", b"0", false)?;
            let request = nazo_state::native::StreamDelivery {
                group: b"group",
                consumer: b"one",
                after: b">",
                count: 1,
                no_ack: false,
            };
            assert_eq!(db.visit_xreadgroup(b"events", request, |_, _| Ok(()))?, 1);
            store.written_prefix()?.sync()?;
            if action == "write-exit" {
                // Exit with a distinctive status before the store's destructor runs.
                std::process::exit(75);
            }
        }
        "checkpoint" => {
            #[cfg(target_os = "android")]
            {
                eprintln!("canonical: {:?}", fs::canonicalize(dir));
                for path in dir.ancestors() {
                    eprintln!(
                        "{path:?} open/sync: {:?}",
                        fs::File::open(path).map(|f| f.sync_all())
                    );
                }
                for file in [".lock", "state.wal"] {
                    eprintln!(
                        "{file} open: {:?}",
                        fs::OpenOptions::new()
                            .read(true)
                            .write(true)
                            .open(dir.join(file))
                    );
                }
            }
            let store = DurableStore::open_with_shards(dir, 8)?;
            eprintln!("opened");
            verify(&store, false)?;
            store.checkpoint()?;
            eprintln!("checkpointed");
            let db = Native::new(&store);
            db.lset(b"list", 130, b"new")?;
            assert_eq!(db.xack(b"events", b"group", &[b"9007199254740993-1"])?, 1);
            store.remove(b"gone")?;
        }
        "browser" => {
            let mut store = DurableStore::open_with_shards(dir, 8)?;
            verify(&store, false)?;
            assert!(store.read(b"web", |v| v == Some(b"tail"))?);
            store.checkpoint()?;
            Native::new(&store).lset(b"list", 130, b"new")?;
            store.put(b"web", b"native", None)?;
            store.export_wal(fs::File::create_new(dir.join("export.wal"))?)?;
        }
        "read" | "reopen" => verify(&WriteStore::open_with_shards(dir, 2)?, action == "read")?,
        _ => panic!("unexpected phase"),
    }
    Ok(())
}

#[test]
fn wal_checkpoint_and_tail() -> io::Result<()> {
    if let Some(dir) = std::env::var_os("NAZO_CROSS_DIR") {
        return phase(Path::new(&dir), &std::env::var("NAZO_CROSS_PHASE").unwrap());
    }
    let path = std::env::temp_dir().join(format!("nazo-cross-{}", std::process::id()));
    fs::create_dir(&path)?;
    for action in ["write", "checkpoint", "read"] {
        phase(&path, action)?;
    }
    fs::remove_dir_all(path)
}
