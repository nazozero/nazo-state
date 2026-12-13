#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true
unset LD_PRELOAD H158_OBS RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
bash clocks.sh
cp ../sq6-a/identity.py .
cp ../sq6-p/sections.py .
sed "s|actual/tools/redis_compat|anchor/tools/redis_compat|;s|thread/tools/redis_compat|anchor/tools/redis_compat|" ../sq6-q/public.py >public.py
for a in anchor read catalog combine;do
    python3 -B identity.py "$a" |cmp - "out/$a.tree"
done
date -u
bash ../sq6-a/release.sh anchor read catalog combine >out/release-status.log 2>&1 &
release=$!
(cd ../sq6-z; bash build.sh && echo 0 >built || { echo 1 >built;exit 1; }) >../sq6-z/build.log 2>&1 &
native=$!
bash gates.sh >out/gates-status.log 2>&1 &
checks=$!
rc=0
wait "$release" || rc=1
wait "$checks" || rc=1
wait "$native" || echo "Z blocked"
test "$rc" = 0
date -u
