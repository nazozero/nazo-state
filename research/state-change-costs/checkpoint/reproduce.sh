#!/usr/bin/env bash
set -eu -o pipefail
if [[ $# != 3 ]]; then
    echo "usage: bash reproduce.sh BASE_CHECKOUT CANDIDATE_CHECKOUT OUTPUT" >&2
    exit 1
fi
base=$(realpath "$1")
candidate=$(realpath "$2")
mkdir -p "$3"
output=$(realpath "$3")
source_dir=$(cd "$(dirname "$0")" && pwd)
rollback="$candidate/research/encoded-path-costs/receipts/clock-rollback.tar.gz"
tar -xOf "$rollback" wall.c | cc -shared -fPIC -O2 -x c - -ldl -o "$output/wall.so"
for arm in base candidate; do
    if [[ $arm == base ]]; then engine=$base; else engine=$candidate; fi
    consumer="$output/consumer-$arm"
    mkdir -p "$consumer/src/bin"
    cp "$source_dir/probe.rs" "$consumer/src/main.rs"
    tar -xOf "$rollback" rollback.rs > "$consumer/src/bin/rollback.rs"
    cp "$engine/Cargo.lock" "$consumer/Cargo.lock"
    cat > "$consumer/Cargo.toml" <<EOF
[package]
name = "checkpoint-probe"
version = "0.0.0"
edition = "2024"

[dependencies]
nazo-state = { path = "$engine", features = ["persistence"] }

[profile.release]
debug = 0
codegen-units = 1
lto = "thin"
EOF
    CARGO_TARGET_DIR="$consumer/target" cargo build --release --manifest-path "$consumer/Cargo.toml"
    cp "$consumer/target/release/checkpoint-probe" "$output/probe-$arm"
    cp "$consumer/target/release/rollback" "$output/clock-$arm"
done
python3 "$source_dir/run.py" "$output"
