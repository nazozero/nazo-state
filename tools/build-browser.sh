#!/usr/bin/env bash
set -euo pipefail

# wasm64 has no prebuilt Rust standard library.
args=(build --locked --release -p nazo-state --no-default-features --features persistence,search --example browser)
cargo "${args[@]}" --target wasm32-unknown-unknown
CARGO_TARGET_WASM64_UNKNOWN_UNKNOWN_RUSTFLAGS='--cfg getrandom_backend="custom"' \
    cargo +nightly-2026-12-26 "${args[@]}" --target wasm64-unknown-unknown -Zbuild-std=std,panic_abort

for arch in wasm32 wasm64; do
    wasm-bindgen --target web --out-dir "target/web/$arch" \
        "target/$arch-unknown-unknown/release/examples/browser.wasm"
done
cp crates/nazo-state/examples/browser/{browser,opfs,values,shared,hub,owner,wire}.js target/web/
cp LICENSE crates/nazo-state/examples/browser/npm/* target/web/
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["version"])')
(cd target/web && npm pkg set version="$version")
python3 -B tools/pgo/notices.py browser
