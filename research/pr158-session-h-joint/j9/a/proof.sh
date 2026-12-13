#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
for a in "$@";do
    dst="usage-$a"
    mkdir "$dst"
    tar -C "$a" -cf - --exclude='target*' . | tar xf - -C "$dst"
    python3 -B check-entry.py "$dst"
    (cd "$dst";cargo test --locked -j6 -p nazo-state-server --lib -- count_observation_entries --nocapture --test-threads=1) >"out/entry-$a.log" 2>&1
    sed -n 's/^.*OBS-H /OBS-H /p' "out/entry-$a.log" >"out/$a.hits"
    grep -q '^test result: ok. 1 passed' "out/entry-$a.log"
    test "$(wc -l <"out/$a.hits")" = 20
done
