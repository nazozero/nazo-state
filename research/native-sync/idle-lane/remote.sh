#!/usr/bin/env bash
set -euo pipefail
cd "${1:?stage}"
stage=$PWD
export CARGO_HOME=$stage/cargo RUSTUP_HOME=$stage/rustup PATH=$stage/cargo/bin:$PATH
tar -xf idle.tgz
bh=idle/research/parallel-batched
python3 idle-tools/prepare.py idle-tools/sparse.rs "$bh/src/bin/sparse-acquire.rs"
cargo +1.100.0 test -j3 --release --all-features --locked --manifest-path idle/Cargo.toml > idle-tests.log
cargo +1.100.0 build -j3 --release --locked --features parallel --manifest-path "$bh/Cargo.toml" --target-dir "$stage/idle-target" --bin parallel-batched-bench --bin sparse-acquire --bin witness-loss
NAZO_STUDY_IDLE_LANE=1 python3 "$bh/loss-witness.py" "$stage/idle-target/release/witness-loss" "$stage/idle-loss" > idle-loss.log
python3 idle-tools/run.py "$stage/idle-target/release/parallel-batched-bench" "$stage/idle-target/release/sparse-acquire" "$stage/idle-results"
