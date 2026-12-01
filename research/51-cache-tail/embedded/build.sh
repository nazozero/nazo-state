#!/bin/sh
# Start from a clean, detached af3f425 worktree and keep all edits research-only.
set -eu
: "${1:?provide path to af3f425 worktree}"
base=$(realpath "$1")
study=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
test "$(git -C "$base" rev-parse HEAD)" = af3f425c13d345e168eddb91dec60ee53baee237
out="$base/acceptance/causal_open"
mkdir -p "$out"
git -C "$base" show HEAD:acceptance/open/main.rs > "$out/main.rs"
patch -s "$out/main.rs" "$study/driver.patch"
git -C "$base" show HEAD:acceptance/open/resp.rs > "$out/resp.rs"
cp "$study/cache.rs" "$out/cache.rs"
if ! grep -q '^name = "causal-open"$' "$base/acceptance/Cargo.toml"; then
cat >> "$base/acceptance/Cargo.toml" <<'EOF'

[[bin]]
name = "causal-open"
path = "causal_open/main.rs"
EOF
fi
cargo +1.100.0 build --release --locked --manifest-path "$base/acceptance/Cargo.toml" --bin causal-open
