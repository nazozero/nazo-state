#!/bin/bash
set -euo pipefail
export CARGO_INCREMENTAL=0 CARGO_NET_OFFLINE=true RUSTUP_TOOLCHAIN=1.100.0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=4
unset LD_PRELOAD CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
mkdir -p out
label=$1
case "$label" in
    anchor|bound) source=../acct43/$label
         receipt=../acct43/out/$label.tree; expected=8192;;
    retired) source=retired; receipt=out/retired.tree; expected=0;;
    *) exit 2;;
esac
test ! -e probe
mkdir probe
tar -C "$source" --exclude='target*' -cf - .|tar -C probe -xf -
python3 -B ../identity.py probe|tee "out/pre-$label.tree"|cut -d' ' -f2-|cmp - <(cut -d' ' -f2- "$receipt")
python3 -B probe.py "$label" "$expected"
python3 -B ../identity.py probe >"out/inspected-$label.tree"
(cd probe; CARGO_TARGET_DIR="$PWD/../target-probe" cargo test --locked -p nazo-state-server --lib "h46_slot_lifetime_$label" -- --nocapture --test-threads=1) >"out/test-$label.log" 2>&1
grep -F 'H46 ' "out/test-$label.log"|tee "out/seen-$label.txt"
grep -F 'test result: ok. 1 passed' "out/test-$label.log" >>"out/seen-$label.txt"
find target-probe/debug/build/nazo-state-server -name 'nazo_state_server-*' -type f -perm -111 -print0|sort -z|xargs -0 -r sha256sum >"out/probe-$label.id"
test -s "out/probe-$label.id"
mv probe "probed-$label"
echo 0 >"saw-$label"
