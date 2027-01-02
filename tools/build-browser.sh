#!/usr/bin/env bash
set -euo pipefail

features=persistence,timeseries,probabilistic
search=false
if [[ $# == 1 && $1 == --search ]]; then
    features+=,search
    search=true
elif (( $# )); then
    echo "Usage: $0 [--search]" >&2
    exit 2
fi

# wasm64 has no prebuilt Rust standard library.
args=(build --locked --release -p nazo-state --no-default-features --features "$features" --example browser)
cargo "${args[@]}" --target wasm32-unknown-unknown
CARGO_TARGET_WASM64_UNKNOWN_UNKNOWN_RUSTFLAGS='--cfg getrandom_backend="custom"' \
    cargo +nightly-2026-12-26 "${args[@]}" --target wasm64-unknown-unknown -Zbuild-std=std,panic_abort

for arch in wasm32 wasm64; do
    wasm-bindgen --target web --out-dir "target/web/$arch" \
        "target/$arch-unknown-unknown/release/examples/browser.wasm"
done
cp crates/nazo-state/examples/browser/{browser,bytes,opfs,values,shared,hub,owner,wire}.js target/web/
cp LICENSE crates/nazo-state/examples/browser/npm/* target/web/
printf '\nexport const supportsSearch = %s;\n' "$search" >> target/web/index.js
version=$(python3 -c 'import tomllib; print(tomllib.load(open("Cargo.toml", "rb"))["workspace"]["package"]["version"])')
(cd target/web && npm pkg set version="$version")
python3 -B tools/pgo/notices.py browser "$@"

# Keep the package asset tree identical to the browser runtime, including
# import.meta.url-relative workers. Never mix files from different builds.
runtime=packages/nazo_state/runtime
mkdir -p "$runtime"/{wasm32,wasm64}
cp target/web/{*.js,LICENSE,THIRD_PARTY_NOTICES} "$runtime/"
for arch in wasm32 wasm64; do
    cp target/web/"$arch"/{browser.js,browser_bg.wasm} "$runtime/$arch/"
done
