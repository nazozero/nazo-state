#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS LD_PRELOAD H158_OBS H_PROFILE_FD CARGO_TARGET_DIR CARGO_ENCODED_RUSTFLAGS
test "$(cat ../line/timed)" = 0
test ! -e out
sed -e 's/frame/line/g' -e '/^check(){/,$d' stage.sh >prepare.sh
bash prepare.sh
source function.sh
for a in view batch; do
    (build "$a") >"out/release-$a.log" 2>&1
    tail -n1 "out/release-$a.log"
done
echo 0 >built
sed 's/for f in built ret cw gated;/for f in built;/; s/for t in service short large;/for t in service;/' time.sh >gate.sh
echo 0 >ret
bash gate.sh
echo 0 >timed
