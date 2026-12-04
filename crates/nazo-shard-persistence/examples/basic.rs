//! Run with `cargo run -p nazo-shard-persistence --example basic`.
use nazo_shard_persistence::{Config, Engine};
use std::{error::Error, fs, io, path::PathBuf};

struct ExampleDir(PathBuf);

impl ExampleDir {
    fn create() -> io::Result<Self> {
        for suffix in 0u64.. {
            let path = std::env::temp_dir().join(format!(
                "nazo-shard-example-{}-{suffix}",
                std::process::id()
            ));
            match fs::create_dir(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::other("no available temporary directory name"))
    }
}

impl Drop for ExampleDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let directory = ExampleDir::create()?;
    let key = b"greeting";
    let store = Engine::open(&directory.0, Config::default())?;
    store.try_put(key.to_vec(), b"hello".to_vec())?; // Visible in memory now.
    store.drain_shard(store.shard_for(key))?; // This shard's prefix has reached the OS.
    store.close()?;

    let reopened = Engine::open(&directory.0, Config::default())?;
    reopened.read(key, |value| assert_eq!(value, Some(b"hello".as_slice())));
    reopened.close()?;
    println!("Recovered greeting = hello");
    Ok(())
}
