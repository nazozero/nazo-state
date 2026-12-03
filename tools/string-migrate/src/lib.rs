//! Host integration for the single-shard, snapshot-on-clean-handoff Kevy profile.
use kevy_embedded::{Config, Store};
use std::{error::Error, path::Path};

pub type Result<T> = std::result::Result<T, Box<dyn Error>>;

/// This handle cannot be cloned or used after the host callback exits.
/// The underlying store never escapes. Scoped workers must join before return.
pub struct PermanentBytes(Store);

impl PermanentBytes {
    pub fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>> {
        Ok(self.0.get(key)?)
    }
    pub fn set(&self, key: &[u8], value: &[u8]) -> Result<()> {
        if !self.0.set(key, value)? {
            return Err("set refused".into());
        }
        Ok(())
    }
    pub fn remove(&self, key: &[u8]) -> Result<bool> {
        Ok(self.0.del(&[key])? == 1)
    }
}

pub fn open_snapshot(path: &Path) -> Result<Store> {
    let store = Store::open(
        Config::default()
            .with_persist(path)
            .without_aof()
            .with_shards(1)
            .with_ttl_reaper_manual(),
    )?;
    if store.open_report().corrupt || store.open_report().dropped_bytes != 0 {
        return Err("Kevy reported incomplete recovery".into());
    }
    Ok(store)
}

/// Called once by the business executable launched by 'session'. No AOF/ACK guarantee
/// during the callback. The supervisor accepts this seal only after the process exits.
pub fn kevy_session(job: impl FnOnce(&PermanentBytes) -> Result<()>) -> Result<()> {
    let dir = std::env::var_os("NAZO_KEVY_DIR").ok_or("managed Kevy session required")?;
    let receipt = std::env::var_os("NAZO_KEVY_SEAL").ok_or("missing private seal path")?;
    let store = PermanentBytes(open_snapshot(Path::new(&dir))?);
    job(&store)?;
    if !store.0.save_snapshot()? {
        return Err("snapshot unavailable".into());
    }
    drop(store);
    std::fs::File::create_new(receipt)?.sync_all()?;
    Ok(())
}
