#!/bin/bash
set -euo pipefail
test ! -e local
test "$(cat staged)" = 0
mkdir local
tar -C anchor --exclude='target*' -cf - .|tar -C local -xf -
tar -C local -xzf local.tar.gz
cmp local/Cargo.lock anchor/Cargo.lock
python3 -B identity.py local |tee out/local.tree|cmp - expected.tree
sha256sum local.tar.gz local/{Cargo.lock,Cargo.toml,rust-toolchain.toml} >out/local-inputs.txt
cp expected.tree out/expected.tree
echo 0 >init-local
