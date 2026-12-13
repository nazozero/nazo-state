#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
test "$(cat ../cost36/timed)" = 0
test "$(cat ../hold35/timed)" = 0
test ! -e decode
(cd ../hold35;sha256sum --quiet -c out/links35.txt)
mkdir -p decode out
cp ../hold35/out/{checked-reuse.tree,reuse.id} out/
tar -C ../hold35/check-reuse --exclude='target*' --exclude='./extra.rs' -cf - .|tar -C decode -xf -
python3 -B ../identity.py decode |sed 's/^decode /check-reuse /'|cmp - out/checked-reuse.tree
python3 -B ../cost36/change.py decode
printf '\n' >>decode/src/native/tests.rs
cat extra.rs >>decode/src/native/tests.rs
rustfmt --edition 2024 --config skip_children=true decode/src/native/{mod,string,tests}.rs
python3 -B ../identity.py decode |tee out/decode.tree
for name in mod string;do cmp "decode/src/native/$name.rs" "../cost36/decode/src/native/$name.rs";done
diff -qr ../hold35/check-reuse/src decode/src >out/changes.txt || test $? = 1
test "$(wc -l <out/changes.txt)" = 3
echo 0 >ready
date -u
(cd decode; CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j5 -p nazo-state-server --bin nazo-state-server) >out/decode-release.log 2>&1
python3 -B ../identity.py decode|cmp - out/decode.tree
sha256sum decode/target-builtin/release/nazo-state-server >out/decode.id
readelf -n decode/target-builtin/release/nazo-state-server|grep 'Build ID' >>out/decode.id
date -u;echo 0 >built
