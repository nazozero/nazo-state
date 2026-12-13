#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0
unset LD_PRELOAD CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test "$(cat profiled)" = 0
case "$1" in local) d=../joint33/local;; reuse) d=reuse;; *) exit 2 ;; esac
a=diag-$1
test ! -d "$a"
mkdir "$a"
tar -C "$d" --exclude='target*' -cf - . | tar -C "$a" -xf -
cmp "$a/Cargo.lock" ../joint33/local/Cargo.lock
python3 -B ../identity.py "$a" |sed "s/^$a /$1 /"|cmp - out/$1.tree
python3 -B instrument.py "$a"
python3 -B ../identity.py "$a" >"out/diag-$1.tree"
(cd "$a";CARGO_TARGET_DIR="$PWD/target-count" cargo build --locked -j5 -p nazo-state-server --bin nazo-state-server) >"out/diag-$1.log" 2>&1
s=$a/target-count/debug/nazo-state-server
sha256sum "$s" fields.txt count.sh instrument.py >out/diag-$1.id
readelf -n "$s"|grep 'Build ID' >>out/diag-$1.id
echo 0 >count-$1
date -u
