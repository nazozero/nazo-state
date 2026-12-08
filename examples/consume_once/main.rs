mod redeem;

use nazo_state::DurableStore;
use redeem::consume_once;
use std::{env, fs, io};

fn main() -> io::Result<()> {
    let path = env::args_os().nth(1).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "pass a new directory for the example database",
        )
    })?;
    fs::create_dir(&path)?;
    {
        let db = DurableStore::open(&path)?;
        db.insert(b"token:17".to_vec(), b"order:246".to_vec())?;
        assert!(consume_once(&db, b"token:17", b"receipt:17", |id| id.to_vec())?);
    }
    let db = DurableStore::open(path)?;
    assert!(!consume_once(
        &db,
        b"token:17",
        b"receipt:17",
        |_| unreachable!()
    )?);
    assert!(db.read(b"receipt:17", |r| r == Some(b"order:246"))?);
    Ok(())
}
