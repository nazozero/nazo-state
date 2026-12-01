#!/bin/sh
set -eu
cd "$(dirname "$0")"
export RUSTUP_TOOLCHAIN=1.100.0
scratch_dir=$(mktemp -d /dev/shm/nazo-49-verify.XXXXXX)
trap 'rm -rf "$scratch_dir"' EXIT
rustc -V
python3 --version
cargo fmt --all -- --check
cargo clippy --locked --offline --all-targets -- -D warnings
cargo test --locked --offline --release --all-targets
cargo run --locked --offline --release --example shape -- "$scratch_dir/case" > "$scratch_dir/shape.json"
python3 evidence/model.py > "$scratch_dir/model.json"
python3 evidence/bind.py > "$scratch_dir/bind.json"
for receipt in shape model bind; do
    cmp "$scratch_dir/$receipt.json" "evidence/$receipt.json"
    echo "$receipt.json exactly reproduced"
done
