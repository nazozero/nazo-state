//! Open the same counter before and after a RESP server owns the directory.
use nazo_state::{DecimalI64, DurableStore};
use std::{env, io, sync::Arc};

fn main() -> io::Result<()> {
    let path = env::args_os()
        .nth(1)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "expected a data directory"))?;
    let db = Arc::new(DurableStore::open(path)?);
    let counts = db.typed::<str, DecimalI64>();
    let value = match counts.read("jobs:done", |v| v)? {
        Some(value) => value,
        None => {
            counts.set_owned("jobs:done", DecimalI64(41))?;
            41
        }
    };
    println!("jobs:done = {value}");
    Ok(())
}
