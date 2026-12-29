mod native_observe;
use std::{fmt::Write, io};

fn main() -> io::Result<()> {
    native_observe::observe(|out, kind| {
        write!(out, ",\"native_type\":\"{kind}\"").unwrap();
        Ok(())
    })
}
