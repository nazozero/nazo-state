#!/usr/bin/env bash
set -euo pipefail
cd "${1:?study stage}"
stage=$PWD
export CARGO_HOME=$stage/cargo RUSTUP_HOME=$stage/rustup PATH=$stage/cargo/bin:$PATH
for a in parent lazy; do
    tar -xf "$a.tgz"
    (cd "$a" && git init -q && gzip -dc ../observer.patch.gz | git apply)
    cargo +1.100.0 build -j3 --locked --release --manifest-path "$a/acceptance/Cargo.toml" --target-dir "$stage/$a-target" --bin acceptance-closed
    cp "$a-target/release/acceptance-closed" "$a-accept"
done
python3 memory.py "$stage" results
