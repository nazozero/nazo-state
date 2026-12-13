#!/bin/bash
set -eu
export RUSTUP_TOOLCHAIN=1.100.0
for p in built gated;do
    while ! test -s "$p";do sleep 5;done
    test "$(cat "$p")" = 0
done
bash check.sh && echo 0 >checked || { echo 1 >checked;exit 1; }
bash measure.sh short long service large count && echo 0 >timed || { echo 1 >timed;exit 1; }
