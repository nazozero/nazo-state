"""Paired embedded field edits using the existing public-API consumer (Linux).
Run from the repository root: python3 research/compact-wal/fields.py OUT.csv DISK_DIR
"""
import csv
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

root = Path(__file__).resolve().parents[2]
output, data_dir = map(Path, sys.argv[1:])
source = (root / "research/state-change-costs/field/probe.rs").read_text()
opener = "let db = Arc::new(PersistentStore::<SYNC>::open_with_shards(path, 4)?);"
setup = """// Seed an ordinary journal so that both modes measure the same file.
    drop(PersistentStore::<false>::open_with_shards(path, 4)?);
    let store = if env::var_os("FIELD_FIXED").is_some() {
        PersistentStore::<SYNC>::open_with_shards_and_clock(path, 4, nazo_state::FixedClock::new())?
    } else { PersistentStore::<SYNC>::open_with_shards(path, 4)? };
    let db = Arc::new(if env::var_os("FIELD_COMPACT").is_some() {
        store.with_compact_wal()
    } else { store });"""
seed = "db.put(key, &expected, deadline)?;"
timing = "let after = counts::sample();"
finish = 'println!("{wall},{cpu},{p99},{alloc},{realloc},{bytes},{wal}");'
for needle in (opener, seed, timing, finish):
    assert source.count(needle) == 1, needle
source = source.replace(opener, setup).replace(
    seed, seed + '\n    let wal_before = fs::metadata(Path::new(path).join("state.wal"))?.len();'
).replace(
    timing, timing + '\n    let wal_bytes = fs::metadata(Path::new(path).join("state.wal"))?.len() - wal_before;'
).replace(
    finish, 'println!("{wall},{cpu},{p99},{alloc},{realloc},{bytes},{wal},{wal_bytes}");'
)
source = source.replace("use std::sync::Arc;", "use std::{path::Path, sync::Arc};")
probe = root / "examples/compact_field_probe.rs"
with probe.open("x") as f:
    f.write(source)
try:
    build = subprocess.run(
        ["cargo", "build", "--locked", "--release", "--features", "fixed-clock",
         "--example", probe.stem, "--message-format=json"],
        cwd=root, text=True, stdout=subprocess.PIPE, check=True,
    )
    binary = next(obj["executable"] for line in build.stdout.splitlines()
                  if (obj := json.loads(line)).get("executable")
                  and obj["target"]["name"] == probe.stem)
finally:
    probe.unlink()
data_dir.mkdir(parents=True, exist_ok=True)
fields = ["round", "mode", "row_bytes", "ttl", "fixed_clock", "updates", "compact",
          "wall_ns", "cpu_ns", "p99_ns", "wal_bytes"]
with output.open("w", newline="") as f:
    writer = csv.writer(f)
    writer.writerow(fields)
    for rnd in range(4):
        for mode in ("write", "sync"):
            for size, ttl, fixed, count in ((64, 0, 0, 256), (16384, 0, 0, 192),
                                            (524288, 0, 0, 96), (16384, 1, 0, 192),
                                            (16384, 1, 1, 192), (524288, 1, 1, 96)):
                for compact in ((0, 1) if rnd % 2 == 0 else (1, 0)):
                    env = dict(os.environ)
                    env.pop("FIELD_FIXED", None)
                    if fixed:
                        env["FIELD_FIXED"] = "1"
                    env.pop("FIELD_COMPACT", None)
                    if compact:
                        env["FIELD_COMPACT"] = "1"
                    with tempfile.TemporaryDirectory(dir=data_dir) as db:
                        line = subprocess.check_output(
                            [binary, db, mode, str(size), str(count), str(ttl)],
                            env=env, text=True,
                        )
                    wall, cpu, p99, _, _, _, _, wal_bytes = map(int, line.strip().split(","))
                    writer.writerow((rnd, mode, size, ttl, fixed, count, compact, wall, cpu, p99, wal_bytes))
                    f.flush()
