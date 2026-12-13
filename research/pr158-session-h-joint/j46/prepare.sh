#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
test ! -e retired
case "$1" in
 pu5) src=../acct43;;
 iqu) src=../bind43;;
 *) exit 2;;
esac
test "$(cat "$src/rc")" = 0
mkdir -p out
mkdir retired
tar -C "$src/bound" --exclude='target*' -cf - . |tar -C retired -xf -
python3 -B ../identity.py retired|cut -d' ' -f2-|cmp - <(cut -d' ' -f2- "$src/out/bound.tree")
grep -q 'c2a7d5404948fd212b568f3c05fa52ba804c327b' "$src/out/bound.tree"
cp "$src"/out/bound.tree out/
python3 -B change.py
rustfmt --edition 2024 --config skip_children=true retired/crates/nazo-state-server/src/{client.rs,embedded.rs,embedded/session_tests.rs}
diff -qr "$src/bound/crates" retired/crates >out/changes.txt||test $? = 1
test "$(wc -l <out/changes.txt)" = 3
python3 -B ../identity.py retired|tee out/retired.tree
date -u
echo 0 >ready
