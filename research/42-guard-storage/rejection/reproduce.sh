#!/usr/bin/env bash
set -eu

here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
base=af3f425c13d345e168eddb91dec60ee53baee237
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
targets="${CARGO_TARGET_DIR:-$work/target}"
export CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0

for variant in base fixed; do
    tree="$work/$variant"
    export CARGO_TARGET_DIR="$targets/$variant"
    mkdir "$tree"
    git -C "$repo" archive "$base" Cargo.toml Cargo.lock README.md src | tar -x -C "$tree"
    cp "$here/drop_probe.rs" "$tree/src/durable_rejected_tx_probe.rs"
    cp "$here/public_reader.rs" "$tree/src/public_reader.rs"
    cat >> "$tree/src/durable.rs" <<'RS'

#[cfg(test)]
#[path = "durable_rejected_tx_probe.rs"]
mod rejected_tx_probe;
#[cfg(test)]
#[path = "public_reader.rs"]
mod rejected_tx_public_reader;
RS
    if [ "$variant" = base ]; then
        export NAZO_EXPECT_REJECTED_MASK=0
    else
        patch -d "$tree" -p1 < "$here/failure-unlock.patch"
        export NAZO_EXPECT_REJECTED_MASK=3
    fi
    cargo +1.100.0 test --manifest-path "$tree/Cargo.toml" --locked \
        --features persistence --lib durable::rejected_tx_ \
        -- --nocapture --test-threads=1
done
