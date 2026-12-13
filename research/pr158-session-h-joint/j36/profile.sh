#!/bin/bash
set -euo pipefail
test "$(cat ../hold35/timed)" = 0
test ! -e out/sample.jsonl
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS RUSTFLAGS
(cd ../joint33; sha256sum --quiet -c out/links.txt)
mkdir -p out
cp ../joint33/out/{local,anchor,base}.tree out/
sha256sum ../joint33/bin/{anchor,local,base}/embedded-native ../parts27/{libsample.so,sample.rs} sample.py profile.sh SCOPE.md >out/sample.txt
date -u
python3 -B sample.py >out/sample.jsonl
test "$(wc -l <out/sample.jsonl)" = 3
date -u
