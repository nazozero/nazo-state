#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
test "$(cat ../load39/rc)" = 0
(cd ../load39;sha256sum --quiet -c out/links39.txt)
test ! -e focus
mkdir focus out
ln -s ../load39/anchor anchor
cp ../load39/out/{anchor,first,base}.{tree,id} out/
python3 -B ../identity.py anchor|cmp - out/anchor.tree
tar -C anchor --exclude='target*' -cf - . | tar -C focus -xf -
python3 -B change.py
python3 -B ../identity.py focus|tee out/focus.tree
diff -qr anchor/crates focus/crates >out/focus-changes.txt||test $? = 1
test "$(wc -l <out/focus-changes.txt)" = 1
date -u;echo 0 >ready-focus
(cd focus;CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j5 -p nazo-state-server --bin nazo-state-server)>out/focus-release.log 2>&1
python3 -B ../identity.py focus|cmp - out/focus.tree
s=focus/target-builtin/release/nazo-state-server
sha256sum "$s" >out/focus.id
readelf -n "$s"|grep 'Build ID' >>out/focus.id
date -u;echo 0 >built-focus
