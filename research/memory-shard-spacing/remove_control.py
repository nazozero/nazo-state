"""Temporary alternative to the optional-entry chain. Always checks TTL under the lock."""
from pathlib import Path
import sys,subprocess,os,shutil
root=Path(sys.argv[1]).resolve()
p=root/"split/src/store.rs"
old=p.read_text()
a=""".ok()
            .map(|e| e.remove().0);
        let live = removed.as_ref().is_some_and(Record::live);
        drop(table);
        removed.and_then(|e| live.then_some(e.value))"""
b=""".ok()?
            .remove().0;
        let live = removed.live();
        drop(table);
        live.then_some(removed.value)"""
assert old.count(a)==1
try:
    p.write_text(old.replace(a,b))
    subprocess.run(["cargo","build","--locked","--offline","--release","--bin","memory-isolation"],cwd=root/"split/research/memory-isolation",env=dict(os.environ,CARGO_TARGET_DIR=str(root/"target")),check=True)
    shutil.copy2(root/"target/release/memory-isolation",root/"direct-remove")
finally:
    p.write_text(old)
