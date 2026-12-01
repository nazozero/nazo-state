//! Controlled journal experiment, not a service or a production candidate.
//! Reuses the actual journal implementation and unchanged serialized records.
#[allow(dead_code)]
#[path = "../../../../src/journal.rs"]
mod journal;
use std::{fs, io, path::Path, time::Instant};
fn main() -> io::Result<()> {
    let args: Vec<_> = std::env::args().collect();
    let mut journal = journal::Journal::open(Path::new(&args[1]), |_| Ok(()))?;
    let payloads: Vec<_> = args[3..].iter().map(fs::read).collect::<io::Result<_>>()?;
    let start = Instant::now();
    let result = if args[2] == "group" {
        journal.append_batch(payloads.iter().map(Vec::as_slice))
    } else {
        let mut result = Ok(());
        for bytes in &payloads {
            result = journal.append_batch(std::iter::once(bytes.as_slice()));
            if result.is_err() { break; }
        }
        result
    };
    println!("mode={} records={} elapsed_ns={} result={:?}", args[2], payloads.len(), start.elapsed().as_nanos(), result);
    Ok(())
}

