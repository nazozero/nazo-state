#!/usr/bin/env python3
"""Build the scoped isolated hash clone from pinned official sources."""
import hashlib
from pathlib import Path
import re
import shutil

area=Path(__file__).resolve().parent
base=Path("/eng/final1")
root=area/"source"
registry=Path("/usr/local/cargo/registry/src/index.crates.io-1949cf8c6b5b557f")
official=registry/"kevy-hash-7.0.0"
clone=area/"kevy-hash"

root.mkdir()
for name in ("src","crates","bench","tests"):
    shutil.copytree(base/name,root/name,ignore=shutil.ignore_patterns("target","__pycache__"))
for name in ("Cargo.toml","Cargo.lock","rust-toolchain.toml","README.md"):
    shutil.copyfile(base/name,root/name)
shutil.copytree(official,clone)
p=clone/"Cargo.toml"
s=p.read_text()
assert s.count("[features]")==1
p.write_text(s.replace("[features]","[features]\nhash-study-count = []"))

p=clone/"src/lib.rs"
s=p.read_text()
add='''#[cfg(feature = "std")]
fn hash_study() -> &'static (std::collections::hash_map::RandomState, bool) {
    static SETTINGS: std::sync::OnceLock<(std::collections::hash_map::RandomState, bool)> =
        std::sync::OnceLock::new();
    SETTINGS.get_or_init(|| (
        std::collections::hash_map::RandomState::new(),
        std::env::var("KEVY_HASH_STUDY").as_deref() == Ok("random"),
    ))
}

#[cfg(all(feature = "std", feature = "hash-study-count"))]
static STUDY_ACTIVE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
#[cfg(all(feature = "std", feature = "hash-study-count"))]
static STUDY_CALLS: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);

/// Isolated diagnostics. Do not include these counters in recorded timings.
#[cfg(all(feature = "std", feature = "hash-study-count"))]
pub fn hash_study_counting(enable: bool) -> u64 {
    use core::sync::atomic::Ordering::Relaxed;
    STUDY_ACTIVE.store(enable, Relaxed);
    STUDY_CALLS.swap(0, Relaxed)
}

/// Verify the actual selected computation on the benchmark's 16-byte keys.
#[cfg(all(feature = "std", feature = "hash-study-count"))]
pub fn hash_study_verify(key: &[u8; 16]) -> bool {
    use core::hash::BuildHasher;
    let (salt, random) = hash_study();
    let supplied = salt.hash_one(key.as_slice());
    supplied == salt.hash_one(key)
        && key.as_slice().kevy_hash() == if *random { supplied } else { hash_bytes_pipelined(key) }
}

'''
start=s.index("impl KevyHash for [u8] {")
end=s.index("#[cfg(feature = \"alloc\")]",start)
prior=s[start:end]
a='''    fn kevy_hash(&self) -> u64 {
        hash_bytes_pipelined(self)
    }'''
b='''    fn kevy_hash(&self) -> u64 {
        #[cfg(all(feature = "std", feature = "hash-study-count"))]
        {
            use core::sync::atomic::Ordering::Relaxed;
            if STUDY_ACTIVE.load(Relaxed) {
                STUDY_CALLS.fetch_add(1, Relaxed);
            }
        }
        #[cfg(feature = "std")]
        {
            use core::hash::BuildHasher;
            let (salt, random) = hash_study();
            if *random {
                return salt.hash_one(self);
            }
        }
        hash_bytes_pipelined(self)
    }'''
assert prior.count(a)==1
p.write_text(s[:start]+add+prior.replace(a,b)+s[end:])

manifest=root/"bench/Cargo.toml"
m=manifest.read_text()
assert m.count("[dependencies]")==1
m=m.replace("[dependencies]",'''[features]
hash-study-count = ["kevy-hash/hash-study-count"]

[dependencies]
kevy-hash = { version = "=7.0.0" }''')
m+='''\n[patch.crates-io]
kevy-hash = { path = "../../kevy-hash" }
'''
manifest.write_text(m)
lock=root/"bench/Cargo.lock"
s=lock.read_text()
pat=r'(\[\[package\]\]\nname = "kevy-hash"\nversion = "7.0.0"\n)(?:source = "[^"]+"\nchecksum = "[^"]+"\n)'
s,n=re.subn(pat,r'\1',s)
assert n==1
name_at=s.index('name = "nazo-state-acceptance"')
next_package=s.index("[[package]]",name_at)
local=s[name_at:next_package]
local=local.replace(' "kevy-embedded",',' "kevy-embedded",\n "kevy-hash",',1)
lock.write_text(s[:name_at]+local+s[next_package:])

p=root/"bench/closed/main.rs"
s=p.read_text()
anchors=[
    ("        let cpu_window_start = Instant::now();",'''        #[cfg(feature = "hash-study-count")]
        if timed { kevy_hash::hash_study_counting(true); }
        let cpu_window_start = Instant::now();'''),
    ("        let cpu_window_ns = cpu_window_start.elapsed().as_nanos() as u64;",'''        let cpu_window_ns = cpu_window_start.elapsed().as_nanos() as u64;
        #[cfg(feature = "hash-study-count")]
        if timed { eprintln!("KEVY_HASH_CALLS {}", kevy_hash::hash_study_counting(false)); }'''),
]
for a,b in anchors:
    assert s.count(a)==1,a
    s=s.replace(a,b)
a='''    let c = Config::parse()?;'''
if a not in s:
    a='''    let c = Config::parse().map_err(err)?;'''
if a not in s:
    a='''    let c = Config::parse().map_err(|error| error.to_string())?;'''
assert s.count(a)==1,a
s=s.replace(a,a+'''
    if c.mode != "memory" {
        return Err("isolated hash clone only permits Memory".into());
    }
''')
a='''    let data = Data::new(&c);'''
assert s.count(a)==1,a
s=s.replace(a,a+'''
    #[cfg(feature = "hash-study-count")]
    {
        let keys = data.keys.iter().chain(&data.absent);
        for key in keys {
            assert!(kevy_hash::hash_study_verify(key));
        }
        eprintln!("KEVY_HASH_IDENTITY {}", data.keys.len() + data.absent.len());
    }
''')
p.write_text(s)
# The native engine remains byte-identical by construction.
for file in (root/"src").rglob("*.rs"):
    assert file.read_bytes()==(base/file.relative_to(root)).read_bytes()

