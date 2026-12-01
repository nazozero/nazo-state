#!/bin/sh
set -eu
: "${1:?provide path to af3f425 worktree passed to build.sh}"
base=$(realpath "$1")
study=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
mkdir -p "$base/acceptance/official_open"
cp "$base/acceptance/causal_open/"*.rs "$base/acceptance/official_open/"
patch -s "$base/acceptance/official_open/main.rs" "$study/official.patch"
if ! grep -q '^name = "official-open"$' "$base/acceptance/Cargo.toml"; then
cat >> "$base/acceptance/Cargo.toml" <<'EOF'

[[bin]]
name = "official-open"
path = "official_open/main.rs"
EOF
fi
cargo +1.100.0 build --release --locked --manifest-path "$base/acceptance/Cargo.toml" --bin official-open
