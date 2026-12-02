"""Prepare a same-executable comparison changing only the shard RwLock implementation."""
import argparse
from pathlib import Path
import shutil

def change(path, old, new):
    s = path.read_text()
    assert s.count(old) == 1, path
    path.write_text(s.replace(old, new))

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("production", type=Path)
    parser.add_argument("output", type=Path)
    a = parser.parse_args()
    a.output.mkdir()
    other = a.output / "std-shard"
    other.mkdir()
    shutil.copytree(a.production / "src", other / "src")
    manifest = (a.production / "Cargo.toml").read_text().split("[workspace]")[0]
    (other / "Cargo.toml").write_text(manifest.replace('name = "nazo-state"', 'name = "std-shard"'))
    (other / "src" / "shard_lock.rs").write_text(Path(__file__).with_name("shard_lock.rs").read_text())
    change(other/"src/lib.rs", "mod store;", "mod shard_lock;\nmod store;")
    change(other/"src/store.rs", "use parking_lot::{RwLock, RwLockWriteGuard};",
           "use crate::shard_lock::{RwLock, RwLockWriteGuard};")
    change(other/"src/store/batch.rs","use parking_lot::RwLockWriteGuard;","use crate::shard_lock::RwLockWriteGuard;")
    bench = a.output/"bench"
    shutil.copytree(a.production/"bench", bench, ignore=shutil.ignore_patterns("target"))
    manifest = bench/"Cargo.toml"
    change(manifest, 'nazo-state = { path = "..",',
           f'std-shard = {{ path = "../std-shard" }}\nnazo-state = {{ path = "{a.production.resolve()}",')
    engine = bench/"closed/engines.rs"
    s=engine.read_text()
    start,end = s.index("pub struct Nazo {"),s.index("pub struct Durable {")
    engine.write_text(s[:end]+s[start:end].replace("Nazo","NazoStd").replace("nazo_state::","std_shard::")+s[end:])
    change(bench/"closed/main.rs", '            let b = engines::Nazo::new(c, d);',
           '            if std::env::var("SHARD_LOCK").as_deref() == Ok("std") {\n'
           '                let b = engines::NazoStd::new(c, d);\n'
           '                return Ok(execute(&b, d, c, ticks)?.0);\n'
           '            }\n            let b = engines::Nazo::new(c, d);')

if __name__=="__main__":
    main()
