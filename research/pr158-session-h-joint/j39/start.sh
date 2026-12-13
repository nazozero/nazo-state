#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
test "$(cat profile.rc)" = 0
test ! -e "$1"
sha256sum --quiet -c out/profile.txt
python3 -B ../identity.py anchor |cmp - out/anchor.tree
mkdir "$1"
tar -C anchor --exclude='target*' -cf - .|tar -C "$1" -xf -
case "$1" in
    first) python3 -B args.py "$1";;
    *) exit 2;;
esac
rustfmt --edition 2024 --config skip_children=true "$1"/crates/nazo-state-server/src/{resp,resp/inline}.rs
python3 -B ../identity.py "$1"|tee "out/$1.tree"
diff -qr anchor/crates "$1/crates" >"out/$1-changes.txt"||test $? = 1
date -u;echo 0 >"ready-$1"
(cd "$1";CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j5 -p nazo-state-server --bin nazo-state-server) >out/"$1"-release.log 2>&1
python3 -B ../identity.py "$1"|cmp - "out/$1.tree"
s=$1/target-builtin/release/nazo-state-server
sha256sum "$s" >out/"$1".id
readelf -n "$s"|grep 'Build ID' >>out/"$1".id
ln -s "../../$s" tcp/bin/"$1"
date -u
echo 0 >"built-$1"
