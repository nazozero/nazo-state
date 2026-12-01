#!/bin/sh
set -eu
base=$(realpath "${1:?pass a separate, disposable af3f425 source tree}")
study=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
if ! grep -Fq 'fn research_lock_address' "$base/src/store.rs"; then
    cat "$study/observer.rs" >> "$base/src/store.rs"
fi
if ! grep -Fq 'name = "r33-routing"' "$base/acceptance/Cargo.toml"; then
    sed -i '/^\[dependencies\]$/a kevy-hash = "=7.0.0"' "$base/acceptance/Cargo.toml"
    sed -i '/^name = "nazo-state-acceptance"$/,/^]/ { /^ "kevy-embedded",$/a\ "kevy-hash",
    }' "$base/acceptance/Cargo.lock"
    cat >> "$base/acceptance/Cargo.toml" <<'INNER'

[[bin]]
name = "r33-routing"
path = "r33-routing.rs"
INNER
fi
cp "$study/main.rs" "$base/acceptance/r33-routing.rs"
cargo +1.100.0 build --release --locked --manifest-path "$base/acceptance/Cargo.toml" --bin r33-routing
