#!/bin/sh
# Use a checkout containing the exact historical af3f425 object. Cargo uses its locked dependencies.
set -eu
repo=${1:?pass the local nazo-state git checkout}
scripts=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
ref=af3f425c13d345e168eddb91dec60ee53baee237
case "$(rustc --version)" in
  'rustc 1.100.0 (0ef1bc386 2026-11-09)') ;;
  *) echo 'use Rust 1.100.0 (0ef1bc386)' >&2; exit 1;;
esac
staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
mkdir "$staging/src" "$staging/examples"
for f in Cargo.toml Cargo.lock src/lib.rs src/store.rs src/durable.rs src/commit.rs src/journal.rs
do
    git -C "$repo" show "$ref:$f" > "$staging/$f"
done
cp "$scripts/physical_alias.rs" "$scripts/alias_real_fixture.rs" "$staging/examples/"
cargo run --locked --features persistence --manifest-path "$staging/Cargo.toml" --example alias_real_fixture -- "$staging/new-data"
