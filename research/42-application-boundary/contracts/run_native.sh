#!/usr/bin/env bash
set -euo pipefail
src=${1:?provide an af3f425 checkout}
src=$(cd "$src" && pwd)
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
(
  cd "$src"
  sha256sum -c "$here/native-inputs.sha256" >&2
)
mkdir -p "$work/src" "$work/examples"
cp "$src"/Cargo.{toml,lock} "$work"
cp "$src"/src/*.rs "$work/src"
cp "$here/native.rs" "$work/examples/duplicate_key.rs"
cd "$work"
exec 9>/tmp/nazo-state-round5-timing.lock
flock 9
rustc +1.100.0 -Vv
cargo +1.100.0 run --locked --no-default-features --example duplicate_key
sha256sum "$work/target/debug/examples/duplicate_key" | awk '{print "executable_sha256=" $1}'
