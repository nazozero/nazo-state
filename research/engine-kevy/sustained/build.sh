#!/bin/sh
set -eu
cd /work/sustained86
sha_expected=63c27c6d0ec4bc9d240355889f85066121b46ede
test "$(git get-tar-commit-id < source.tar)" = "$sha_expected"
tar -xf source.tar -C src
cp sustained.rs src/acceptance/closed/
cat >> src/acceptance/Cargo.toml <<'TOML'

[[bin]]
name = "sustained-ttl"
path = "closed/sustained.rs"
TOML
cd src
CARGO_TARGET_DIR=/work/sustained86/target taskset -c 4-8 cargo +1.100.0 build --offline --locked --release -j4 \
    --bin sustained-ttl --manifest-path acceptance/Cargo.toml >../build.log 2>&1
