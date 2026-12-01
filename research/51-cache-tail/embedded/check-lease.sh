#!/bin/sh
set -eu
: "${1:?provide path to af3f425 worktree passed to build.sh}"
base=$(realpath "$1")
study=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
cp "$study/lease_oracle.rs" "$base/acceptance/lease_oracle.rs"
if ! grep -q '^name = "lease-oracle"$' "$base/acceptance/Cargo.toml"; then
cat >> "$base/acceptance/Cargo.toml" <<'EOF'

[[bin]]
name = "lease-oracle"
path = "lease_oracle.rs"
EOF
fi
cargo +1.100.0 run --release --locked --manifest-path "$base/acceptance/Cargo.toml" --bin lease-oracle
