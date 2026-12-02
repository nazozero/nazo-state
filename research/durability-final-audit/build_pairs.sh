#!/usr/bin/env bash
# The directory argument contains production/, v1/, final/ source trees.
# Only the production benchmark adapter's open path is changed.
set -euo pipefail
script_dir=$(cd "$(dirname "$0")" && pwd)
cd "$1"
export CARGO_TARGET_DIR="$PWD/target"
mkdir -p production/research/parallel-batched
cp final/research/parallel-batched/{Cargo.toml,Cargo.lock,main.rs} production/research/parallel-batched/
python3 - <<'PY'
from pathlib import Path

manifest = Path("production/research/parallel-batched/Cargo.toml")
text = manifest.read_text()
assert '["worker-wal", "command-aof"]' in text
manifest.write_text(text.replace('["worker-wal", "command-aof"]', '["persistence"]'))

driver = Path("production/research/parallel-batched/main.rs")
text = driver.read_text()
start = text.index("        Ok(Self(if c.engine")
end = text.index("\n    fn set(", start)
open_serial = "        Ok(Self(DurableStore::open_with_shards(&c.directory,c.shards).map_err(err)?))\n    }"
driver.write_text(text[:start] + open_serial + text[end:])
PY

for layout in production v1 final; do
    if [ "$layout" = production ]; then
        # Resolve the feature-off lock once, then build against it.
        cargo +1.100.0 build --offline --release \
            --manifest-path "$layout/research/parallel-batched/Cargo.toml" \
            --features parallel --bin parallel-batched-bench
    else
        cargo +1.100.0 build --offline --locked --release \
            --manifest-path "$layout/research/parallel-batched/Cargo.toml" \
            --features parallel --bin parallel-batched-bench
    fi
    cp target/release/parallel-batched-bench "driver-$layout"
done
python3 "$script_dir/pair.py" .
