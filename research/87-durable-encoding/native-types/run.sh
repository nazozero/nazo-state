#!/bin/sh
# Supply the "work" directory produced by ../engine/build.py.
# Both source snapshots are treated as read-only; build and data are private.
set -eu
: "${1:?usage: run.sh /path/to/engine-fixture-work}"
workdir=$(cd "$1" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
test "$(rustc --version)" = 'rustc 1.100.0 (0ef1bc386 2026-11-09)'
scratchdir=$(mktemp -d)
trap 'rm -rf "$scratchdir"' EXIT
for form in v1 f12; do
    target_dir="$scratchdir/$form"
    mkdir -p "$target_dir/examples"
    cp "$workdir/$form/Cargo.toml" "$workdir/$form/Cargo.lock" "$target_dir/"
    cp -R "$workdir/$form/src" "$target_dir/"
    cp "$here/native_types.rs" "$target_dir/examples/"
    cargo build --quiet --locked --features persistence --example native_types --manifest-path "$target_dir/Cargo.toml"
    for phase in populate maintain verify; do
        "$target_dir/target/debug/examples/native_types" "$phase" "$target_dir/db" "$form"
    done
done
