#!/bin/bash
# From a sibling of line. Wait for all timed windows before profiling.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset LD_PRELOAD H_PROFILE_FD H158_OBS H_REGISTER RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test "$(cat ../line/timed)" = 0
if test -d ../relay;then
    while ! test -s ../relay/timed;do sleep 10;done
    test "$(cat ../relay/timed)" = 0
fi
test "$(git hash-object sample.rs)" = b22d3dbb96b127ad7c8312f1e94f4195070a210b
mkdir -p bin
cp ../line/tcp/{client,run.py} .
for a in base anchor joint;do
    ln -s "../../line/tcp/bin/$a" "bin/$a"
    (cd ../line;sha256sum --quiet -c <(grep -E '^[a-f0-9]{64} ' out/"$a".id))
done
rustc --edition 2024 -O --crate-type cdylib sample.rs --extern libc="$(find ../anchor/target-builtin/release -name 'liblibc-*.rlib' -print -quit)"
(sha256sum bin/* client run.py sample.rs libsample.so survey.py;addr2line --version|head -1;date -u) >identity.txt
taskset -c 143-150 python3 -B survey.py base anchor joint >summary.jsonl
test "$(wc -l <summary.jsonl)" = 27
sha256sum summary.jsonl >>identity.txt
date -u
