#!/usr/bin/env python3
"""Fork the pinned CMAC crate only in a scratch acceptance workspace."""
import hashlib
from pathlib import Path
import sys
import tarfile

root, archive, module = map(Path, sys.argv[1:])
assert hashlib.sha256(archive.read_bytes()).hexdigest() == "ac78aa94ce13e432b332a4d1bf2eff167d3a2520188ee05b337180a42fd2e62e"
vendor = root / "study-vendor"
vendor.mkdir()
with tarfile.open(archive) as package:
    package.extractall(vendor, filter="data")
crate = vendor / "cmac-0.8.0"
manifest = crate / "Cargo.toml"
manifest.write_text(manifest.read_text().replace('name = "cmac"', 'name = "cmac-reused"', 1).replace('name = "cmac"\npath = "src/lib.rs"', 'name = "cmac_reused"\npath = "src/lib.rs"', 1))

path = crate / "src/block_api.rs"
s = path.read_text().replace("    state: Block<C>,", "    state: Block<C>,\n    subkeys: [Block<C>; 2],", 1)
old = "        Self { cipher, state }"
assert s.count(old) == 1
s = s.replace(old, """        let mut zero = Default::default();
        cipher.encrypt_block(&mut zero);
        let key1 = C::dbl(zero);
        let key2 = C::dbl(key1.clone());
        Self { cipher, state, subkeys: [key1, key2] }""")
s = s.replace("let Self { cipher, state } = self;", "let Self { cipher, state, .. } = self;")
s = s.replace("let Self { state, cipher } = self;", "let Self { state, cipher, subkeys } = self;")
start = s.index("        let mut subkey =")
end = s.index("        cipher.encrypt_block(state);", start)
s = s[:start] + """        xor(state, &buf);
        if pos == buf.len() {
            xor(state, &subkeys[0]);
        } else {
            state[pos] ^= 0x80;
            xor(state, &subkeys[1]);
        }
""" + s[end:]
s = s.replace("            self.state.zeroize();", "            self.state.zeroize();\n            self.subkeys.zeroize();")
s += """
/// Borrow an already expanded block-cipher key.
#[derive(Clone, Copy)]
#[allow(missing_debug_implementations)]
pub struct CipherRef<'a, C>(&'a C);

impl<C: BlockSizeUser> BlockSizeUser for CipherRef<'_, C> {
    type BlockSize = C::BlockSize;
}

impl<C: BlockCipherEncrypt> BlockCipherEncrypt for CipherRef<'_, C> {
    #[inline]
    fn encrypt_with_backend(&self, f: impl BlockCipherEncClosure<BlockSize = Self::BlockSize>) {
        self.0.encrypt_with_backend(f);
    }
}

impl<C: CmacCipher> CmacCore<C>
where
    Block<C>: Dbl,
{
    #[inline]
    pub(crate) fn fresh_borrowed(&self) -> CmacCore<CipherRef<'_, C>> {
        CmacCore {
            cipher: CipherRef(&self.cipher),
            state: Default::default(),
            subkeys: self.subkeys.clone(),
        }
    }
}
"""
path.write_text(s)
path = crate / "src/lib.rs"
path.write_text(path.read_text() + """
impl<C: CmacCipher> Cmac<C>
where
    cipher::Block<C>: dbl::Dbl,
{
    /// Start a fresh message with this key, regardless of current message state.
    #[inline]
    pub fn fresh_borrowed(&self) -> Cmac<block_api::CipherRef<'_, C>> {
        Cmac::compose(self.core.fresh_borrowed(), Default::default())
    }
}
""")

manifest = root / "acceptance/Cargo.toml"
manifest.write_text(manifest.read_text().replace('cmac = "=0.8.0"',
    'cmac = "=0.8.0"\ncmac-reused = { path = "../study-vendor/cmac-0.8.0" }', 1))

bench = root / "acceptance/observer/native_read.rs"
s = bench.read_text()
s = s.replace("use keyed_cmac::CmacBuilder;", "use keyed_cmac::CmacBuilder;\nmod reuse_key;\nuse reuse_key::ReusedBuilder;")
s = s.replace("    let cmac = Store::with_hasher_and_shards(c.keys, c.shards, CmacBuilder::random());",
"""    let mut seed = [0;16];
    getrandom::fill(&mut seed).expect("study store key");
    let cmac = Store::with_hasher_and_shards(c.keys, c.shards, CmacBuilder::from_key(&seed));
    let reuse = Store::with_hasher_and_shards(c.keys, c.shards, ReusedBuilder::from_key(&seed));
""")
s = s.replace("        cmac.insert(*k, d.value(i, 0).to_vec());", "        cmac.insert(*k, d.value(i, 0).to_vec());\n        reuse.insert(*k, d.value(i, 0).to_vec());")
s = s.replace("        cmac.read(k, |v| assert_eq!(v.unwrap().as_slice(), d.value(i, 0)));",
"""        cmac.read(k, |v| assert_eq!(v.unwrap().as_slice(), d.value(i, 0)));
        reuse.read(k, |v| assert_eq!(v.unwrap().as_slice(), d.value(i, 0)));
""")
s = s.replace('        println!("aes_hw={} value={value}", aes::hardware_accelerated());',
"""        assert_eq!(value, native_read_reused(&reuse, key));
        reuse_key::verify(key);
        println!("aes_hw={} value={value}", aes::hardware_accelerated());""")
s = s.replace("    let perm = if rep % 2 == 0 { [0, 1] } else { [1, 0] };",
    "    let perm = [[0,1,2], [1,2,0], [2,0,1], [2,1,0], [1,0,2], [0,2,1]][rep];")
s = s.replace("            let cmac = &cmac;", "            let cmac = &cmac;\n            let reuse = &reuse;")
s = s.replace("                        _ => unreachable!(),",
"""                        2 => phase(mode, seed, domain, &mut h, &mut role, |i| {
                            reuse.read(&keys[i], |v| verify(v.map(Vec::as_slice), d, i, hit))
                        }),
                        _ => unreachable!(),""",1)
s = s.replace('(["stock","cmac"][engine])', '(["stock","cmac","reuse"][engine])')
s += """
#[unsafe(no_mangle)]
#[inline(never)]
pub fn native_read_reused(store: &Store<[u8;16], Vec<u8>, ReusedBuilder>, key: &[u8;16]) -> u64 {
    store.read(key, |v| v.map_or(0, |v| fingerprint(v)))
}
"""
bench.write_text(s)
(bench.parent / "reuse_key.rs").write_bytes(module.read_bytes())
adapter = bench.parent / "keyed_cmac.rs"
s = adapter.read_text().replace(
    "        Self(<MacState as KeyInit>::new_from_slice(&key).unwrap())",
    """        Self::from_key(&key)
    }
    pub fn from_key(key: &[u8;16]) -> Self {
        Self(<MacState as KeyInit>::new_from_slice(key).unwrap())""")
adapter.write_text(s)
