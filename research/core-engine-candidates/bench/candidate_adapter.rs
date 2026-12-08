use nazo_core_candidate::{Edit, Engine, Mode};
use std::{io, path::Path};

pub struct Memory(Engine);
impl Memory {
    pub fn new() -> Self {
        Self(Engine::with_shards(256))
    }

    pub fn put(&self, key: &[u8], value: &[u8]) {
        self.0.put_bytes(key, value, 0).unwrap();
    }
    pub fn put_owned(&self, key: &[u8], value: Vec<u8>) {
        self.0.put(key, value, 0).unwrap();
    }
    pub fn read(&self, key: &[u8]) -> u64 {
        self.0.read(key, super::decode).unwrap()
    }
    pub fn take(&self, key: &[u8]) -> Vec<u8> {
        self.0.remove(key).unwrap().unwrap().into_vec()
    }

    pub fn increment(&self, key: &[u8]) {
        self.0
            .update(key, |v| {
                let n = super::decode(v.map(|e| e.value)) + 1;
                Ok((Edit::Put(n.to_le_bytes().to_vec(), 0), ()))
            })
            .unwrap();
    }

    pub fn transfer(&self, keys: [&[u8]; 2]) {
        self.0
            .transaction(&keys, |v| {
                let a = super::decode(v[0].as_ref().map(|e| e.value)).wrapping_sub(1);
                let b = super::decode(v[1].as_ref().map(|e| e.value)).wrapping_add(1);
                Ok((
                    vec![
                        Edit::Put(a.to_le_bytes().to_vec(), 0),
                        Edit::Put(b.to_le_bytes().to_vec(), 0),
                    ],
                    (),
                ))
            })
            .unwrap();
    }

    pub fn transfer_fixed(&self, keys: [&[u8]; 2]) {
        self.0
            .transaction_fixed(keys, |[a, b]| {
                let a = super::decode(a.map(|e| e.value)).wrapping_sub(1);
                let b = super::decode(b.map(|e| e.value)).wrapping_add(1);
                Ok((
                    [
                        Edit::Put(a.to_le_bytes().to_vec(), 0),
                        Edit::Put(b.to_le_bytes().to_vec(), 0),
                    ],
                    (),
                ))
            })
            .unwrap();
    }

    pub fn nx(&self, key: &[u8], val: Vec<u8>) -> bool {
        self.0.insert_if_absent(key, val, 0).unwrap()
    }
}

pub struct Disk<const SYNC: bool>(Engine);
impl<const SYNC: bool> Disk<SYNC> {
    pub fn open(path: &Path) -> io::Result<Self> {
        Engine::open_with_shards(path, if SYNC { Mode::Sync } else { Mode::Write }, 256).map(Self)
    }
    pub fn read(&self, key: &[u8]) -> u64 {
        self.0.read(key, super::decode).unwrap()
    }
    pub fn put(&self, key: &[u8], value: &[u8]) {
        self.0.put_bytes(key, value, 0).unwrap();
    }
    pub fn checkpoint(&self) {
        self.0.checkpoint().unwrap();
    }

    pub fn deadline(&self) -> u64 {
        self.0
            .deadline_after(std::time::Duration::from_secs(3600))
            .unwrap()
    }
    pub fn expire(&self, key: &[u8], expiry: Option<u64>) {
        self.0
            .update(key, |old| {
                assert!(old.is_some());
                Ok((Edit::Deadline(expiry.unwrap_or(0)), ()))
            })
            .unwrap();
    }
}
