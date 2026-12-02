"""Diagnostic build of hashbrown 0.17.2. Only table backing alignment varies by process."""
import hashlib
from pathlib import Path
import shutil
import sys

src, registry = map(Path, sys.argv[1:])
vendor = src / "alignment-hashbrown"
shutil.copytree(registry, vendor)
raw = next(p for p in (vendor/"src/raw/mod.rs",vendor/"src/raw.rs") if p.exists())
s = raw.read_text()
needle = "        let TableLayout { size, ctrl_align } = self;"
assert s.count(needle) == 1
s = s.replace(needle, needle + """
        // Read once per process so allocation and deallocation always agree.
        // This feature-local tag applies only to a 64-byte record. Its stride
        // and the number of buckets/control bytes are identical in both arms.
        static MIN_ALIGN: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
        extern crate std;
        let ctrl_align = if size == 64 {
            let mut value = MIN_ALIGN.load(core::sync::atomic::Ordering::Relaxed);
            if value == 0 {
                value = match std::env::var("NAZO_BUCKET_ALIGN").as_deref() {
                    Ok("64") => 64, Ok("stock") => 1, _ => panic!("missing fixed alignment mode")
                };
                MIN_ALIGN.store(value, core::sync::atomic::Ordering::Relaxed);
            }
            ctrl_align.max(value)
        } else { ctrl_align };
""")
raw.write_text(s)
manifest = src / "bench/Cargo.toml"
manifest.write_text(manifest.read_text() + '\n[patch.crates-io]\nhashbrown = { path = "../alignment-hashbrown" }\n')
store = src / "src/store.rs"
with store.open("a") as f:
    f.write("""
impl Store<[u8; 16], Vec<u8>> {
    pub fn observed_bucket_mod64(&self) -> ([usize; 4], usize) {
        let mut shards = [0; 4];
        for shard in &self.shards {
            if let Some(first) = shard.0.read().entries.iter().next() {
                let address = core::ptr::from_ref(first) as usize;
                assert_eq!(address % 16, 0);
                shards[(address % 64) / 16] += 1;
            }
        }
        (shards, size_of::<Record<[u8; 16], Vec<u8>>>())
    }
}
""")
engines = src / "bench/closed/engines.rs"
needle = "            Self {\n                bytes: Some(s),"
s = engines.read_text()
assert s.count(needle) == 1
engines.write_text(s.replace(needle, """            let (residues, stride) = s.observed_bucket_mod64();
            eprintln!("{}", serde_json::json!({"shards":residues, "stride":stride}));
""" + needle))
print(raw.relative_to(src), hashlib.sha256(raw.read_bytes()).hexdigest())
