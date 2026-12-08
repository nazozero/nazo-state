use nazo_state::{ByteStore, Change, PersistentStore};
use std::{io, path::Path, time::Instant};

pub struct Memory(ByteStore);

impl Memory {
    pub fn new() -> Self {
        Self(ByteStore::new(256))
    }

    pub fn put(&self, key: &[u8], value: &[u8]) {
        self.0.put(key, value, None).unwrap();
    }

    pub fn put_owned(&self, key: &[u8], value: Vec<u8>) {
        self.0.insert_bytes(key, value);
    }

    pub fn read(&self, key: &[u8]) -> u64 {
        self.0.read(key, super::decode)
    }

    pub fn take(&self, key: &[u8]) -> Vec<u8> {
        self.0.remove(key).unwrap()
    }

    pub fn increment(&self, key: &[u8]) {
        self.0
            .update(key, |v| {
                let n = super::decode(v.map(|e| e.value)) + 1;
                (Change::set(n.to_le_bytes().to_vec()), ())
            })
            .unwrap();
    }

    pub fn transfer(&self, keys: [&[u8]; 2]) {
        self.0
            .transaction(keys, |v| {
                let a = super::decode(v[0].map(|e| e.value)).wrapping_sub(1);
                let b = super::decode(v[1].map(|e| e.value)).wrapping_add(1);
                (
                    [
                        Change::set(a.to_le_bytes().to_vec()),
                        Change::set(b.to_le_bytes().to_vec()),
                    ],
                    (),
                )
            })
            .unwrap();
    }

    pub fn transfer_fixed(&self, keys: [&[u8]; 2]) {
        self.transfer(keys);
    }

    pub fn nx(&self, key: &[u8], val: Vec<u8>) -> bool {
        self.0
            .update(key, |old| {
                if old.is_none() {
                    (Change::set(val), true)
                } else {
                    (Change::Keep, false)
                }
            })
            .unwrap()
    }
}

pub struct Disk<const SYNC: bool>(PersistentStore<SYNC>);
impl<const SYNC: bool> Disk<SYNC> {
    pub fn open(path: &Path) -> io::Result<Self> {
        PersistentStore::open_with_shards(path, 256).map(Self)
    }

    pub fn read(&self, key: &[u8]) -> u64 {
        self.0.read(key, super::decode).unwrap()
    }
    pub fn put(&self, key: &[u8], value: &[u8]) {
        self.0.put(key, value, None).unwrap();
    }
    pub fn checkpoint(&self) {
        self.0.checkpoint().unwrap();
    }

    pub fn deadline(&self) -> Instant {
        Instant::now() + std::time::Duration::from_secs(3600)
    }
    pub fn expire(&self, key: &[u8], expiry: Option<Instant>) {
        assert!(self.0.set_expiration(key, expiry).unwrap());
    }
}
