"""Create the instrumented example in an empty work directory, never in production files."""
import argparse
import os
from pathlib import Path
import subprocess
import tarfile

parser = argparse.ArgumentParser()
parser.add_argument("repo", type=Path)
parser.add_argument("work", type=Path)
args = parser.parse_args()
base = "af3f425c13d345e168eddb91dec60ee53baee237"
work = args.work.resolve()
work.mkdir(parents=True, exist_ok=False)
archive = subprocess.Popen(["git", "-C", str(args.repo), "archive", base, "src", "Cargo.toml", "Cargo.lock", "README.md"], stdout=subprocess.PIPE)
with tarfile.open(fileobj=archive.stdout, mode="r|") as tar:
    tar.extractall(work, filter="data")
assert archive.wait() == 0
source = work / "src/store.rs"
code = source.read_text()
start = code.index("    #[inline]\n    pub(crate) fn mutate<R, E>")
end = code.index("    /// Atomically read and change a fixed set", start)
copy = code[start:end].replace("fn mutate<R, E>", "fn r33_mutate<R, E>")
copy = copy.replace("        before_publish: impl", "        timing: &mut Option<(Instant, Instant, bool)>,\n        before_publish: impl")
old = "        let mut table = shard.0.write();"
assert copy.count(old) == 1
copy = copy.replace(old, """        let before = Instant::now();
        let immediate = shard.0.try_write();
        let missed = immediate.is_none();
        let mut table = immediate.unwrap_or_else(|| shard.0.write());
        let acquired = Instant::now();
        *timing = Some((before, acquired, missed));""")
public = """
    pub fn r33_probe<R>(&self, key: K, callback: impl FnOnce(Option<EntryRef<'_, V>>) -> (Change<V>, R))
        -> (R, Instant, Instant, bool) {
        let mut stamp = None;
        let r = self.r33_mutate(key, callback, &mut stamp, |_, _| Ok::<_, Infallible>(())).unwrap().0;
        let (before, after, missed) = stamp.unwrap();
        (r, before, after, missed)
    }
    pub fn r33_address(&self, key: &K) -> (usize, usize, usize) {
        let hash = self.hash_builder.hash_one(key);
        let ix = self.shard_for(hash);
        let lock = &self.shards[ix].0;
        let table = lock.read();
        let value = table.entries.find(hash, |e| &e.key == key).map_or(0, |e| &e.value as *const V as usize);
        (ix, lock as *const _ as usize, value)
    }
"""
source.write_text(code[:end] + copy + public + code[end:])
example = work / "examples/r33.rs"
example.parent.mkdir()
example.write_bytes(Path(__file__).with_name("probe.rs").read_bytes())
subprocess.run(["cargo", "+1.100.0", "build", "--release", "--locked", "--example", "r33"], cwd=work, check=True)
