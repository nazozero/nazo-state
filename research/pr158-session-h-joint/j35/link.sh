#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_FOCUS
test "$(cat ../joint33/timed)" = 0
test "$(cat release.rc)" = 0
test ! -e bench
(cd ../joint33; sha256sum --quiet -c out/links.txt)
python3 -B ../identity.py reuse |cmp - out/reuse.tree
mkdir -p bench/tcp/bin {on,off}/{out,bin}
cp ../joint33/{memory_wire,capacity}.py bench/
cp ../joint33/tcp/{client,run.py} bench/tcp/
cp ../joint33/embedded.rs off/
for k in off on;do
    cp ../joint33/{cases,window}.py "$k"
    cp -r ../joint33/j8 "$k"
    ln -s anchor "$k/bin/self"
    ln -s anchor "$k/bin/parent"
done
python3 -B schedule.py
for pair in 'anchor local' 'pr anchor' 'base base' 'local reuse';do
    read -r label product <<<"$pair"
    if test "$label" = local;then d=reuse;else d=../joint33/$product; fi
    ln -s "../../../$d/target-builtin/release/nazo-state-server" bench/tcp/bin/$label
    if test "$label" != local;then ln -s "../../../joint33/bin/$product" "off/bin/$label";fi
done
ln -s anchor bench/tcp/bin/self
ln -s ../../joint33/local bench/anchor
ln -s ../reuse bench/local
for label in anchor local; do
    test "bench/$label/target-builtin/release/nazo-state-server" -ef "bench/tcp/bin/$label"
done
for role in anchor local;do
    if test "$role" = anchor; then d=../joint33/local; else d=reuse; fi
    libs=$d/target-builtin/release/build
    lib=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')
    test -f "$lib"
    dep=()
    while read -r p;do dep+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
    for k in on off;do
        if test "$k-$role" = off-anchor;then continue;fi
        mkdir "$k/bin/$role"
        rustc --edition=2024 -C opt-level=3 -C codegen-units=1 -C lto=thin -C debuginfo=1 "$k"/embedded.rs "${dep[@]}" --extern nazo_state="$lib" --cfg native_only -o "$k/bin/$role/embedded-native"
    done
done
for a in local anchor pr base; do
   case "$a" in local) tag=reuse;;anchor) tag=local;;pr) tag=anchor;;base) tag=base;;esac
   dest=out/arm-$a.id
   cat out/$tag.tree > "$dest"
   sha256sum bench/tcp/bin/$a off/bin/$a/embedded-native >> "$dest"
   readelf -n bench/tcp/bin/$a off/bin/$a/embedded-native|grep 'Build ID' >> "$dest"
done
readelf -n on/bin/{local,anchor}/embedded-native |grep 'Build ID' >out/on.id
sha256sum bench/tcp/bin/* {on,off}/bin/*/embedded-native {on,off}/{out/plan.txt,*.rs,*.py} bench/tcp/{client,run.py} bench/*.py ../joint33/wire.py *.py *.sh *.md >out/links35.txt
(cd bench;python3 -B memory_wire.py anchor local >../out/wire.jsonl;python3 -B capacity.py >../out/capacity.jsonl;cd tcp;python3 -B ../wire.py smoke >../../out/proof.jsonl)
test "$(wc -l <out/proof.jsonl)" = 8
echo 0 >passed
date -u
