#!/usr/bin/env bash
set -euo pipefail
# Supply the legacy fa058c81 checkout, adoption checkout and a new work directory.
sources=$(cd "$(dirname "$0")" && pwd)
legacy=$(cd "$1" && pwd)
candidate=$(cd "$2" && pwd)
mkdir "$3"
work=$(cd "$3" && pwd)
for version in legacy candidate; do
    mkdir -p "$work/$version/src"
    cp "$sources/$version.rs" "$work/$version/src/main.rs"
    cat > "$work/$version/Cargo.toml" <<EOF
[package]
name = "migration-$version"
version = "0.1.0"
edition = "2024"
[dependencies]
nazo-state = { path = "${!version}", features = ["fixed-clock"] }
postcard = { version = "=1.2.0", default-features = false, features = ["use-std"] }
EOF
    cp "${!version}/Cargo.lock" "$work/$version/Cargo.lock"
    cargo build --quiet --offline --manifest-path "$work/$version/Cargo.toml" --target-dir "$work/build-$version"
done
old="$work/build-legacy/debug/migration-legacy"
new="$work/build-candidate/debug/migration-candidate"
"$old" seed "$work/original" "$work/deadline"
"$old" export "$work/original" "$work/rows"
"$new" import "$work/new" "$work/rows"
"$new" verify "$work/new" "$work/deadline"
