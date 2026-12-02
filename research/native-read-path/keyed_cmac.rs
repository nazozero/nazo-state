use aes::Aes128Enc;
use cmac::{Cmac, Mac, digest::KeyInit};
use std::hash::{BuildHasher, Hash, Hasher};

type MacState = Cmac<Aes128Enc>;

// One independent OS-generated key for each Store. Cloning the initial CMAC
// state copies the expanded key, not the input, and never calls the OS again.
pub struct CmacBuilder(MacState);
pub struct CmacHasher(MacState);

impl CmacBuilder {
    pub fn random() -> Self {
        let mut key = [0; 16];
        getrandom::fill(&mut key).expect("hash seed");
        Self(<MacState as KeyInit>::new_from_slice(&key).unwrap())
    }
}
impl CmacHasher {
    fn into_tag(self) -> u64 {
        u64::from_be_bytes(self.0.finalize().into_bytes()[..8].try_into().unwrap())
    }
}
impl Hasher for CmacHasher {
    fn write(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }
    fn finish(&self) -> u64 {
        CmacHasher(self.0.clone()).into_tag()
    }
}
impl BuildHasher for CmacBuilder {
    type Hasher = CmacHasher;

    fn build_hasher(&self) -> Self::Hasher {
        CmacHasher(self.0.clone())
    }
    fn hash_one<T: Hash>(&self, value: T) -> u64 {
        let mut mac = self.build_hasher();
        value.hash(&mut mac);
        mac.into_tag()
    }
}

pub fn verify() {
    // RFC 4493 examples 1 and 2. This test key is confined to the KAT.
    let key = 0x2b7e151628aed2a6abf7158809cf4f3cu128.to_be_bytes();
    let input = 0x6bc1bee22e409f96e93d7e117393172au128.to_be_bytes();
    let builder = CmacBuilder(<MacState as KeyInit>::new_from_slice(&key).unwrap());
    assert_eq!(builder.build_hasher().finish(), 0xbb1d6929e9593728);
    for i in 0..=input.len() {
        let mut mac = builder.build_hasher();
        mac.write(&input[..i]);
        mac.write(&input[i..]);
        assert_eq!(mac.finish(), 0x070a16b46b4d4144);
        assert_eq!(mac.finish(), mac.into_tag());
    }
    let store = nazo_state::Store::<Vec<u8>, usize, CmacBuilder>::with_hasher_and_shards(
        8, 256, CmacBuilder::random()
    );
    for len in [0, 1, 7, 8, 15, 16, 17, 64, 257] {
        let data = vec![42u8; len];
        assert_eq!(store.insert(data.clone(), len), None);
        store.read(data.as_slice(), |found| assert_eq!(found.copied(), Some(len)));
        let missing = vec![43u8; len+1];
        store.read(missing.as_slice(), |found| assert!(found.is_none()));
    }
}
