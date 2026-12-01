#!/bin/sh
set -eu
base=$(realpath "${1:?baseline worktree}")
study=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
cp "$study/main.rs" "$base/acceptance/contention.rs"
if ! grep -q '^name = "u51-contention"$' "$base/acceptance/Cargo.toml"; then
cat >> "$base/acceptance/Cargo.toml" <<'EOF'

[[bin]]
name = "u51-contention"
path = "contention.rs"
EOF
fi
cargo +1.100.0 build --release --locked --manifest-path "$base/acceptance/Cargo.toml" --bin u51-contention
