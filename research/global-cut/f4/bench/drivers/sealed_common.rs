use nazo_shard_persistence::{Engine, Config, Mode, FlushPolicy, WriteError};
use std::sync::Arc;

struct Backend {
    db: Engine,
    dir: std::path::PathBuf,
    shards: usize,
}
impl Backend {
    fn observe(&self,key:&[u8],id:u64){self.db.read(key,|v|assert_eq!(u64::from_le_bytes(v.unwrap()[..8].try_into().unwrap()),id));}
    fn config(shards: usize) -> Config {
        Config {
            shards,
            mode: Mode::AsyncWalAndSnapshot,
            flush_policy: FlushPolicy::OsManaged,
            snapshot_wal_bytes: std::env::var("PANEL_ROTATION_BYTES").unwrap().parse().unwrap(),
            ..Config::default()
        }
    }
    fn open(dir: &std::path::Path, shards: usize) -> Self {
        Self { db: Engine::open_sealed(dir.join("live"),Self::config(shards)).unwrap(), dir:dir.into(), shards }
    }
    fn put(&self,key:Vec<u8>,value:Vec<u8>) {
        let key = Arc::<[u8]>::from(key);
        let value = Arc::new(value);
        loop {
            match self.db.try_put_shared(&key, &value) {
                Ok(()) => { self.after_write(&key); break; },
                Err(WriteError::Full) => std::thread::yield_now(),
                Err(e) => panic!("admission failed: {e}"),
            }
        }
    }
    fn expect(&self,key:Vec<u8>,value:&[u8]) {
        self.db.read(&key, |got|assert_eq!(got,Some(value)));
    }
    fn drain(&self) {
        for id in 0..self.shards { self.db.drain_shard(id).unwrap(); }
    }
    fn close(self) { self.db.close().unwrap(); }
    fn stats(&self) -> Vec<(&'static str, u64)> {
        let mut counts=[0;5];
        for id in 0..self.shards {
            let s=self.db.stats(id);
            assert!(s.error.is_none());
            counts[0]+=s.wal_records;
            counts[1]+=s.full;
            counts[2]+=s.snapshots;
            counts[3]+=s.wal_syncs;
            counts[4]+=s.pending as u64;
        }
        ["wal_records","rejected_full","worker_rotations","wal_syncs","pending_after_drain"].into_iter().zip(counts).collect()
    }
    fn generations(dir: &std::path::Path, shards:usize) -> Vec<u64> {
        (0..shards).map(|id| {
            let v=std::fs::read(dir.join("live").join(format!("shard-{id}")).join("manifest")).unwrap();
            assert_eq!(&v[..8],b"NZSMAN01");
            assert_eq!(u32::from_le_bytes(v[8..12].try_into().unwrap()),id as u32);
            assert_eq!(u32::from_le_bytes(v[12..16].try_into().unwrap()),shards as u32);
            u64::from_le_bytes(v[16..24].try_into().unwrap())
        }).collect()
    }
}
