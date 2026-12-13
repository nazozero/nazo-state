#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_FOCUS
for s in checked built guard.rc build.rc count-delta;do test "$(cat "$s")" = 0;done
test "$(wc -l <out/count-delta.jsonl)" = 5
(cd ../hold35;sha256sum --quiet -c out/links35.txt)
python3 -B ../identity.py delta|cmp - out/delta.tree
test ! -e bench
mkdir -p bench/tcp/bin {on,off}/{out,bin/local}
cp ../joint33/{memory_wire,capacity}.py bench/
cp ../joint33/tcp/{client,run.py} bench/tcp/
cp wire.py bench/
ln -s ../../hold35/reuse bench/anchor
ln -s ../delta bench/local
ln -s ../../../delta/target-builtin/release/nazo-state-server bench/tcp/bin/local
for pair in 'anchor local' 'pr pr' 'prior anchor';do
    read -r a orig <<<"$pair"
    ln -s ../../../../hold35/bench/tcp/bin/$orig bench/tcp/bin/$a
    for k in on off;do
        if test "$k-$a" = on-pr;then continue;fi
        ln -s ../../../hold35/$k/bin/$orig $k/bin/$a
    done
done
ln -s anchor bench/tcp/bin/self
for k in on off;do
    cp ../hold35/$k/{cases.py,window.py,embedded.rs} "$k/"
    cp -r ../hold35/$k/j8 "$k/"
    ln -s anchor $k/bin/self
    ln -s anchor $k/bin/parent
done
for label in anchor local; do test "bench/$label/target-builtin/release/nazo-state-server" -ef "bench/tcp/bin/$label";done
d=delta
libs=$d/target-builtin/release/build
    lib=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')
    test -f "$lib"
    dep=()
    while read -r p;do dep+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
for k in on off;do
    rustc --edition=2024 -C opt-level=3 -C codegen-units=1 -C lto=thin -C debuginfo=1 "$k"/embedded.rs "${dep[@]}" --extern nazo_state="$lib" --cfg native_only -o "$k/bin/local/embedded-native"
done
python3 -B plan.py
sha256sum "$lib" on/bin/local/embedded-native off/bin/local/embedded-native bench/tcp/bin/local >out/arm.id
readelf -n {on,off}/bin/local/embedded-native bench/tcp/bin/local|grep 'Build ID' >>out/arm.id
sha256sum bench/tcp/bin/* {on,off}/bin/*/embedded-native {on,off}/{out/plan.txt,*.rs,*.py} bench/tcp/{client,run.py} bench/*.py *.py *.sh *.md *.rs >out/links40.txt
(cd bench;python3 -B memory_wire.py anchor local >../out/wire.jsonl;python3 -B capacity.py >../out/capacity.jsonl;cd tcp;python3 -B ../wire.py smoke >../../out/proof.jsonl)
test "$(wc -l <out/proof.jsonl)" = 16
echo 0 >passed
date -u
