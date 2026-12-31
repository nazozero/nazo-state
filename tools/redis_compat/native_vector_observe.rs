mod native_observe;
use std::io;

fn main() -> io::Result<()> {
    native_observe::observe(|_, kind| {
        if kind != "vectorset" {
            return Err(io::Error::other("native type identity changed"));
        }
        Ok(())
    })
}
