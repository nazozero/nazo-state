#!/usr/bin/env bash
# Argument is the output directory prepared by build.sh (which ends on the candidate).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=$(cd "$1" && pwd)
root=$(git -C "$here" rev-parse --show-toplevel)
git -C "$root" show af3f425c13d345e168eddb91dec60ee53baee237:src/store.rs > "$out/src/src/store.rs"
src="$out/src/acceptance"
mkdir -p "$src/reclaim"
python3 "$here/make-reclaim.py" "$src/reclaim/main.rs"
if ! grep -q 'name="getdel-reclaim"' "$src/Cargo.toml"; then
cat >> "$src/Cargo.toml" <<'TOML'

[[bin]]
name="getdel-reclaim"
path="reclaim/main.rs"
TOML
fi
cargo +1.100.0 build --offline --locked --release --manifest-path "$src/Cargo.toml" --target-dir "$out/target" --bin getdel-reclaim
cp "$out/target/release/getdel-reclaim" "$out/reclaim-stock"
