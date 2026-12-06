#!/usr/bin/env bash
# Run from a clean, disposable checkout with both pinned revisions available.
set -euo pipefail
base=44325f294f171bded4c1c1d11e3caa9b88b9e24f
head=42d57e20efe0822de9a19dfd1e2a6d2c7ef44ea4
out=$(realpath "$1")
test -d "$out"
test -z "$(git status --porcelain)"
engine=crates/nazo-state-server/src/engine.rs
build() {
    cargo +1.100.0 build --release --locked -p nazo-state-server
    cp "${CARGO_TARGET_DIR:-target}/release/nazo-state-server" "$out/$1"
}
git switch --detach "$base"
build main-a
for arm in decoder counter; do
    git apply --unidiff-zero "$out/$arm.patch"
    build "$arm"
    git restore -- "$engine"
done
git switch --detach "$head"
build integrated
git switch --detach "$base"
build main-b
cmp "$out/main-a" "$out/main-b"
git switch --detach "$head"
