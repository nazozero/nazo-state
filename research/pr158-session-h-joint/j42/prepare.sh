#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
test "$(cat ../load39/rc)" = 0
(cd ../load39;sha256sum --quiet -c out/links39.txt)
test ! -e direct
mkdir direct out
ln -s ../load39/anchor anchor
cp ../load39/out/{anchor,base}.{tree,id} out/
python3 -B ../identity.py anchor|cmp - out/anchor.tree
tar -C anchor --exclude='target*' -cf - . | tar -C direct -xf -
python3 -B change.py
d=direct/crates/nazo-state-server
rustfmt --edition 2024 --config skip_children=true "$d"/src/{resp,resp/inline,embedded}.rs "$d"/tests/embedded_commands.rs
python3 -B ../identity.py direct|tee out/direct.tree
diff -qr anchor/crates direct/crates >out/direct-changes.txt||test $? = 1
test "$(wc -l <out/direct-changes.txt)" = 4
date -u
echo 0 >ready-direct
