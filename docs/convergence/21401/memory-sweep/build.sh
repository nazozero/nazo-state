#!/usr/bin/env bash
set -euo pipefail
run=$(cd "$(dirname "$0")/.." && pwd)
cd "$run"
: "${CARGO_HOME:?Use a cache containing the frozen Linux dependencies}"
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_INCREMENTAL=0
rustc +1.100.0 -vV > evidence/rustc.txt
cargo +1.100.0 -V > evidence/cargo.txt
for arm in base candidate; do
    while read -r digest name; do
        case "$name" in
            /eng/final1/bench/*)
                path="$arm/bench/${name#/eng/final1/bench/}"
                echo "$digest  $path" | sha256sum -c - >/dev/null
            ;;
        esac
    done < tools/observer-sha256.txt
    CARGO_TARGET_DIR="$run/build/$arm" cargo +1.100.0 build -j3 --release --locked --offline \
        --manifest-path "$arm/bench/Cargo.toml" --bin acceptance-closed > "evidence/$arm-build.log" 2>&1
    sha256sum "build/$arm/release/acceptance-closed" > "evidence/$arm-elf.sha256"
done
