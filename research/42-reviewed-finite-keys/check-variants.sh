#!/usr/bin/env bash
# Run after build.py --prepare-only. Add --prepare-only here to stage tests without compiling.
set -euo pipefail
work=$(realpath "${1:?usage: check-variants.sh WORK [--prepare-only]}")
fixture_dir=$(cd "$(dirname "$0")" && pwd)
test -f "$work/.factor-reproduction"
for variant in D L DL; do
    variant_dir="$work/correctness-$variant"
    mkdir -p "$variant_dir/examples"
    cp "$work/snapshot"/{Cargo.toml,Cargo.lock,README.md,rust-toolchain.toml} "$variant_dir/"
    cp -R "$work/snapshot/src" "$work/snapshot/tests" "$variant_dir/"
    cp "$work/sources/$variant.rs" "$variant_dir/src/store.rs"
    cp "$fixture_dir/clock_boundary.rs" "$variant_dir/examples/"
    (
        cd "$variant_dir"
        # Always apply to a pristine copy regardless of the work directory's Git ancestry.
        patch --quiet --fuzz=0 -p1 < "$fixture_dir/boundary-test.patch"
        if [[ ${2:-} == --prepare-only ]]; then exit 0; fi
        export CARGO_TARGET_DIR="$work/correctness-target-$variant"
        export CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
        cargo +1.100.0 test --offline --locked --all-features
        cargo +1.100.0 test --offline --locked --no-default-features
        cargo +1.100.0 fmt --check
        cargo +1.100.0 clippy --offline --locked --all-features --all-targets -- -D warnings
        expected=lazy
        if [[ $variant == D ]]; then expected=eager; fi
        cargo +1.100.0 run --offline --locked --no-default-features --example clock_boundary -- "$expected"
    )
done
