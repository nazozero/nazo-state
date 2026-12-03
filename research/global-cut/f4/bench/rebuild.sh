#!/bin/sh
# Linux. Run with: sh rebuild.sh /path/to/nazo-state /new/build
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(cd "$1" && pwd)
mkdir "$2"
b=$(cd "$2" && pwd)
d=$here/drivers
mkdir "$b/prod" "$b/epoch-root" "$b/run"
git -C "$repo" archive a71b8e24aa00e77483b4b4c892ed1c61488ed436 > "$b/prod.tar"
tar xf "$b/prod.tar" -C "$b/prod"
git -C "$repo" archive b0aa63dedec3a0f771068409bdd62b66abe948e0 > "$b/epoch.tar"
tar xf "$b/epoch.tar" -C "$b/epoch-root"
python3 -m zipfile -e "$here/sources/f4-sources.zip" "$b/f4parts"
cp -R "$b/f4parts/serial" "$b/parallel"
cp "$b/f4parts/parallel/engine/src/checkpoint.rs" "$b/parallel/engine/src/checkpoint.rs"
for a in local os f3; do
    python3 "$d/build.py" "$b/prod/research/global-cut" "$d/$a.rs" "$b/run/$a" --target-dir "$b/t-f3" --package nazo-shard-persistence --features ''
done
for a in full reuse f4local f4os; do
    python3 "$d/build.py" "$b/f4parts/serial" "$d/$a.rs" "$b/run/$a" --target-dir "$b/t-f4" --package nazo-shard-persistence --features ''
done
python3 "$d/build.py" "$b/parallel" "$d/reuse.rs" "$b/run/f4parallel" --target-dir "$b/t-parallel" --package nazo-shard-persistence --features ''
python3 "$d/build.py" "$b/epoch-root/research/epoch-image" "$d/epoch.rs" "$b/run/epoch" --target-dir "$b/t-epoch" --package nazo-epoch-image --features ''
python3 "$d/build.py" "$b/prod" "$d/prodwrite.rs" "$b/run/prodwrite" --target-dir "$b/t-prod" --package nazo-state --features fixed-clock
for a in aof_fence aof_snapshot; do
    python3 "$d/build.py" "$d/kevy" "$d/$a.rs" "$b/run/$a" --target-dir "$b/t-kevy" --package paired-kevy --features ''
done
cp -R "$d/harness" "$b/harness"
cargo build --manifest-path "$b/harness/Cargo.toml" --release --locked --bin panel --target-dir "$b/t-memory"
cp "$b/t-memory/release/panel" "$b/run/memory-panel"
# Debug paths enter ELF identity. Make the replay runner check the rebuilt ELF.
memory_sha=$(sha256sum "$b/run/memory-panel" | cut -d ' ' -f1)
sed "s/e63af9973fa286431a3499ab9b503c10c5537237e309a2fd45df2707801e03cc/$memory_sha/" "$d/memory.py" > "$b/run/memory.py"
cp "$d/panel.py" "$d/extra.py" "$d/production.py" "$here/fixtures/portable.py" "$b/run/"
python3 "$here/fixtures/build.py" "$b/run"
cp "$here/run-host.sh" "$b/run/"
(cd "$b/run" && sha256sum memory-panel local os f3 f4os f4local full reuse f4parallel epoch prodwrite aof_fence aof_snapshot portable > rebuilt.sha256)
