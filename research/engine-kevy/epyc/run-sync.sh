#!/usr/bin/env bash
set -euo pipefail
cd "${1:?staging containing the frozen archives}"
stage=$PWD
export CARGO_HOME=$stage/cargo RUSTUP_HOME=$stage/rustup PATH=$stage/cargo/bin:$PATH
for a in v1 v2;do tar -xf "$a.tgz";done
(cd v1 && git init -q && git apply ../worker-wal-minimal.patch)
mkdir -p v1/research
cp -R v2/research/parallel-batched v1/research/
sed -i 's/features = \["worker-wal"\]/features = ["persistence"]/' v1/research/parallel-batched/Cargo.toml
for a in v1 v2; do
    build="$stage/$a-target"
    cargo +1.100.0 build -j3 --locked --release --features parallel --manifest-path "$a/research/parallel-batched/Cargo.toml" --target-dir "$build" --bin parallel-batched-bench
done
mask=$(python3 -c 'import os; print(",".join(map(str,sorted(os.sched_getaffinity(0)))))')
sha256sum v{1,2}-target/release/parallel-batched-bench panel.py v{1,2}/research/parallel-batched/{main.rs,Cargo.lock} > executed.txt
python3 panel.py "$stage/v2-target/release/parallel-batched-bench" "$stage/v1-target/release/parallel-batched-bench" results --cores "$mask"
