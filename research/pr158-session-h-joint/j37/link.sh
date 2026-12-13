#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_FOCUS
for x in built checked build.rc guard.rc prep.rc;do test "$(cat "$x")" = 0;done
sha256sum --quiet -c out/client.txt
(cd ../hold35;sha256sum --quiet -c out/links35.txt)
python3 -B ../identity.py decode|cmp - out/decode.tree
test ! -e bin
mkdir -p bin/local wide/bin wide/out
cp ../cost36/wide/embedded.rs wide/
cp ../cost36/{oracle,embedded}.rs .
for k in . wide;do
    cp ../joint33/{cases,window}.py "$k/"
    cp -r ../joint33/j8 "$k/"
    ln -s anchor "$k/bin/parent"
    ln -s anchor "$k/bin/self"
done
for pair in 'anchor local' 'base base' 'pr pr';do
    read -r label old <<<"$pair"
    ln -s "../../hold35/off/bin/$old" "bin/$label"
done
ln -s ../../decode/target-builtin/release/nazo-state-server tcp/bin/local
test -f tcp/bin/local
for a in local anchor;do
    if test "$a" = local;then d=decode;else d=../hold35/reuse;fi
    libs=$d/target-builtin/release/build
    lib=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')
    test -f "$lib"
    dep=()
    while read -r p;do dep+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
    mkdir -p wide/bin/$a
    for k in wide oracle short;do
        if test "$k" = short && test "$a" = anchor;then continue;fi
        case "$k" in
          wide) input=wide/embedded.rs;dst=wide/bin/$a/embedded-native;;
          short) input=embedded.rs;dst=bin/$a/embedded-native;;
          oracle) input=oracle.rs;dst=wide/bin/$a/oracle;;esac
        rustc --edition=2024 -C opt-level=3 -C codegen-units=1 -C lto=thin -C debuginfo=1 "$input" "${dep[@]}" --extern nazo_state="$lib" --cfg native_only -o "$dst"
    done
    wide/bin/$a/oracle "$a" >"out/oracle-$a.jsonl"
    test "$(wc -l <"out/oracle-$a.jsonl")" = 24
    sha256sum "$lib" bin/$a/embedded-native wide/bin/$a/embedded-native tcp/bin/$a >out/arm-$a.id
    readelf -n bin/$a/embedded-native wide/bin/$a/embedded-native tcp/bin/$a |grep 'Build ID' >>out/arm-$a.id
done
(cd tcp; python3 -B network.py smoke) >out/proof.jsonl
test "$(wc -l <out/proof.jsonl)" = 16
python3 -B plan.py
sha256sum bin/*/embedded-native tcp/bin/* wide/bin/*/embedded-native wide/bin/*/oracle *.md *.rs *.sh *.py tcp/*.{rs,py} wide/{embedded.rs,cases.py,window.py} {.,wide}/out/plan.txt >out/links37.txt
echo 0 >passed
date -u
