use aes::{
    Aes128Enc,
    cipher::{Block, BlockCipherEncBackend, BlockCipherEncClosure, BlockCipherEncrypt, BlockSizeUser},
};
use cmac::{Mac, digest::KeyInit};
use cmac_reused::Cmac;
use std::cell::Cell;
use std::hash::{BuildHasher, Hash, Hasher};
use std::rc::Rc;

type MacState = Cmac<Aes128Enc>;
pub struct ReusedBuilder(MacState);
pub struct ReusedHasher(MacState);

impl ReusedBuilder {
    pub fn from_key(key: &[u8; 16]) -> Self {
        Self(<MacState as KeyInit>::new_from_slice(key).unwrap())
    }
}
impl Hasher for ReusedHasher {
    fn write(&mut self, input: &[u8]) {
        self.0.update(input);
    }
    fn finish(&self) -> u64 {
        u64::from_be_bytes(self.0.clone().finalize().into_bytes()[..8].try_into().unwrap())
    }
}
struct BorrowedHasher<'a>(Cmac<cmac_reused::block_api::CipherRef<'a, Aes128Enc>>);
impl Hasher for BorrowedHasher<'_> {
    fn write(&mut self, input: &[u8]) {
        self.0.update(input);
    }
    fn finish(&self) -> u64 {
        u64::from_be_bytes(self.0.clone().finalize().into_bytes()[..8].try_into().unwrap())
    }
}
impl BuildHasher for ReusedBuilder {
    type Hasher = ReusedHasher;
    fn build_hasher(&self) -> Self::Hasher {
        ReusedHasher(self.0.clone())
    }
    fn hash_one<T: Hash>(&self, value: T) -> u64 {
        let mut mac = BorrowedHasher(self.0.fresh_borrowed());
        value.hash(&mut mac);
        u64::from_be_bytes(mac.0.finalize().into_bytes()[..8].try_into().unwrap())
    }
}

fn unhex(s: &str) -> Vec<u8> {
    s.as_bytes().chunks_exact(2).map(|h|
        u8::from_str_radix(std::str::from_utf8(h).unwrap(),16).unwrap()
    ).collect()
}
fn compare_tags(key: &[u8; 16], msg: &[u8], want: Option<&[u8]>) -> usize {
    let old = <cmac::Cmac<Aes128Enc> as KeyInit>::new_from_slice(key).unwrap();
    let new = ReusedBuilder::from_key(key);
    let mut reference = old.clone();
    reference.update(msg);
    let tag = reference.finalize().into_bytes();
    if let Some(want) = want { assert_eq!(&tag[..], want); }
    for split in 0..=msg.len() {
        let mut stream = new.0.fresh_borrowed();
        stream.update(&msg[..split]);
        stream.update(b"");
        for part in msg[split..].chunks(7) { stream.update(part); }
        assert_eq!(stream.finalize().into_bytes(), tag);
    }
    msg.len() + 1
}

pub fn verify(key: &[u8;16]) {
    let known_key: [u8;16] = unhex("2b7e151628aed2a6abf7158809cf4f3c").try_into().unwrap();
    let known = unhex(concat!("6bc1bee22e409f96e93d7e117393172a","ae2d8a571e03ac9c9eb76fac45af8e51",
        "30c81c46a35ce411e5fbc1191a0a52ef","f69f2445df4f9b17ad2b417be66c3710"));
    let mut checked = 0;
    for (n, tag) in [(0,"bb1d6929e95937287fa37d129b756746"),
                     (16,"070a16b46b4d4144f79bdd9dd04a287c"),
                     (40,"dfa66747de9ae63030ca32611497c827"),
                     (64,"51f0bebf7e3b9d92fc49741779363cfe")] {
        checked += compare_tags(&known_key, &known[..n], Some(&unhex(tag)));
    }
    let data: Vec<u8> = (0..=257u16).map(|n| ((n * 53) ^ (n >> 2)) as u8).collect();
    for len in 0..=257 {
        checked += compare_tags(&[0xa7;16], &data[..len], None);
    }
    let b = ReusedBuilder::from_key(&known_key);
    for len in 0..=257 {
        let mut hash = b.build_hasher();
        data[..len].hash(&mut hash);
        assert_eq!(hash.finish(), b.hash_one(&data[..len]));
    }
    #[derive(Default)]
    struct Bytes(Vec<u8>);
    impl Hasher for Bytes {
        fn write(&mut self, b: &[u8]) { self.0.extend_from_slice(b) }
        fn finish(&self) -> u64 { 0 }
    }
    let mut actual = Bytes::default();
    key.hash(&mut actual);
    let (setup, old, reused) = count_aes(&known_key, &actual.0);
    println!("kat=4 differential_streams={checked} actual_hash_bytes={} setup_aes={setup} old_per_hash_aes={old} reuse_per_hash_aes={reused}", actual.0.len());
}

#[derive(Clone)]
struct Metered(Aes128Enc, Rc<Cell<usize>>);
impl BlockSizeUser for Metered {
    type BlockSize = <Aes128Enc as BlockSizeUser>::BlockSize;
}
impl BlockCipherEncrypt for Metered {
    fn encrypt_with_backend(&self, f: impl BlockCipherEncClosure<BlockSize = Self::BlockSize>) {
        self.0.encrypt_with_backend(MeterClosure(f, &self.1));
    }
}
struct MeterClosure<'a, F>(F, &'a Cell<usize>);
impl<F: BlockSizeUser> BlockSizeUser for MeterClosure<'_, F> {
    type BlockSize = F::BlockSize;
}
impl<F: BlockCipherEncClosure> BlockCipherEncClosure for MeterClosure<'_, F> {
    fn call<B: BlockCipherEncBackend<BlockSize = Self::BlockSize>>(self, b: &B) {
        self.0.call(&MeterBackend(b,self.1));
    }
}
struct MeterBackend<'a, B>(&'a B, &'a Cell<usize>);
impl<B: BlockSizeUser> BlockSizeUser for MeterBackend<'_, B> {
    type BlockSize = B::BlockSize;
}
impl<B: aes::cipher::ParBlocksSizeUser> aes::cipher::ParBlocksSizeUser for MeterBackend<'_, B> {
    type ParBlocksSize = B::ParBlocksSize;
}
impl<B: BlockCipherEncBackend> BlockCipherEncBackend for MeterBackend<'_, B> {
    fn encrypt_block(&self, block: aes::cipher::inout::InOut<'_, '_, Block<Self>>) {
        self.1.set(self.1.get()+1);
        self.0.encrypt_block(block);
    }
}
fn count_aes(key: &[u8;16], msg: &[u8]) -> (usize,usize,usize) {
    use cmac::digest::common::InnerInit;
    let counter = Rc::new(Cell::new(0));
    let cipher = Metered(Aes128Enc::new_from_slice(key).unwrap(), counter.clone());
    let mut old = cmac::Cmac::<Metered>::inner_init(cipher.clone());
    assert_eq!(counter.get(),0);
    let template = Cmac::<Metered>::inner_init(cipher);
    let setup = counter.replace(0);
    old.update(msg);
    let old_tag = old.finalize().into_bytes();
    let repeated = counter.replace(0);
    let mut reused = template.fresh_borrowed();
    reused.update(msg);
    assert_eq!(reused.finalize().into_bytes(),old_tag);
    let per_hash = counter.get();
    assert_eq!((setup,repeated,per_hash),(1,3,2));
    (setup,repeated,per_hash)
}
