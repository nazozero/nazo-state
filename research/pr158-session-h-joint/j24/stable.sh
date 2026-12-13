#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS H_PROFILE_FD H_REGISTER CARGO_TARGET_DIR
test ! -e stable
source function.sh
mkdir stable
tar -C anchor --exclude='target*' -cf - . | tar -C stable -xf -
python3 -B stable.py
rustfmt --edition 2024 --config skip_children=true stable/{src/byte_memory/access.rs,crates/nazo-linux-io/src/lib.rs}
for d in src crates;do
    diff -qr "anchor/$d" "stable/$d" >"out/$d-stable.txt" ||test $? = 1
    cat "out/$d-stable.txt"
    test "$(wc -l <"out/$d-stable.txt")" = 1
done
python3 -B identity.py stable >out/stable.tree
(cat out/*.tree;sha256sum *.py *.rs *.sh *.md;date -u) >out/update.txt
date -u
(build stable) >out/release-stable.log 2>&1 & p=$!
sed -n '/^check(){/,/^}/p' stage.sh |sed 's/cd coarse/cd stable/' >check-stable.sh
source check-stable.sh
(check) >out/test-stable.log 2>&1 & q=$!
rc=0
wait "$q" ||rc=1
if test "$rc" = 0; then
    bash edge.sh stable
    python3 -B - <<'PY'
import json
data=list(map(json.loads,open('out/edge-stable.jsonl')))
assert len(data)==3 and all(r['first']==0 and r['later']<2 for r in data)
PY
    sed '/^(cd ..\/sq6-q/,$d;s/coarse/stable/g' gate.sh |sed '/^cp ..\/access/d' >guard-stable.sh
    sed -i 's/clocks.id/stableclocks.id/g;s/locks.txt/stablelocks.txt/g' guard-stable.sh
    bash guard-stable.sh
fi
wait "$p" ||rc=1
echo "$rc" >stable.rc
date -u
exit "$rc"
