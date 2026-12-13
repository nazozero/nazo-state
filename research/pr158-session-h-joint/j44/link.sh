#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_FOCUS
for s in checked built guard.rc build.rc;do test "$(cat "$s")" = 0;done
(cd ../hold35;sha256sum --quiet -c out/links35.txt)
python3 -B ../identity.py delta|cmp - out/delta.tree
test ! -e bench
mkdir -p bench/tcp/bin off/{out,bin/local} bin
cp ../joint33/{memory_wire,capacity}.py bench/
cp ../joint33/tcp/{client,run.py} bench/tcp/
cp wire.py bench/
cp ../joint33/levels.rs .
ln -s ../../hold35/reuse bench/anchor
ln -s ../delta bench/local
ln -s ../../../delta/target-builtin/release/nazo-state-server bench/tcp/bin/local
ln -s ../../../../hold35/bench/tcp/bin/local bench/tcp/bin/anchor
ln -s anchor bench/tcp/bin/self
ln -s ../../../hold35/off/bin/local off/bin/anchor
ln -s anchor off/bin/self
ln -s anchor off/bin/parent
cp ../hold35/off/{cases.py,window.py,embedded.rs} off/
cp -r ../hold35/off/j8 off/
for label in anchor local; do
    test "bench/$label/target-builtin/release/nazo-state-server" -ef "bench/tcp/bin/$label"
    libs=bench/$label/target-builtin/release/build
    lib=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')
    test -f "$lib"
    dep=()
    while read -r p;do dep+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
    opts=(--edition=2024 -C opt-level=3 -C codegen-units=1 -C lto=thin -C debuginfo=1 "${dep[@]}" --extern nazo_state="$lib")
    rustc "${opts[@]}" motion.rs -o "bin/motion-$label"
    rustc "${opts[@]}" --cfg new_api levels.rs -o "bin/levels-$label"
    if test "$label" = local; then rustc "${opts[@]}" --cfg native_only off/embedded.rs -o off/bin/local/embedded-native;fi
    sha256sum "$lib" "bench/tcp/bin/$label" "off/bin/$label/embedded-native" "bin/motion-$label" "bin/levels-$label" >out/arm-$label.id
    readelf -n "bench/tcp/bin/$label" "off/bin/$label/embedded-native" "bin/motion-$label" "bin/levels-$label"|grep 'Build ID' >>out/arm-$label.id
done
for k in levels motion;do ln -s "$k-anchor" "bin/$k-self";done
python3 -B plan.py
sha256sum bench/tcp/bin/* off/bin/*/embedded-native off/{out/plan.txt,*.rs,*.py} bench/tcp/{client,run.py} bench/*.py *.py *.sh *.md *.rs bin/* >out/links44.txt
(cd bench;python3 -B memory_wire.py anchor local >../out/wire.jsonl;python3 -B capacity.py >../out/capacity.jsonl;cd tcp;python3 -B ../wire.py smoke >../../out/proof.jsonl)
test "$(wc -l <out/proof.jsonl)" = 12
echo 0 >passed
date -u
