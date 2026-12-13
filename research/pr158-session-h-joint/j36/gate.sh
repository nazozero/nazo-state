#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H_FOCUS
test ! -e passed
if test ! -e wide/embedded.rs;then
    mkdir -p wide/bin wide/out
    cp cases.py window.py wide/
    cp -r j8 wide/
    python3 -B width.py
    rustfmt --edition 2024 wide/embedded.rs
    ln -s anchor wide/bin/parent
    ln -s anchor wide/bin/self
    python3 -B plan.py
fi
for a in anchor rank decode;do
    if test -e ok-$a; then continue;fi
    until test -s out/$a.id;do
       if test -f build.rc;then echo "build incomplete $a";exit 2;fi
       sleep 2
    done
    libs=$a/target/release/build
    lib=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')
    test -f "$lib"
    dep=()
    while read -r p;do dep+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
    mkdir -p wide/bin/$a
    for k in oracle wide;do
       if test "$k" = oracle; then input=oracle.rs; dst=bin/$a/oracle;else input=wide/embedded.rs; dst=wide/bin/$a/embedded-native;fi
       rustc --edition=2024 -C opt-level=3 -C codegen-units=1 -C lto=thin -C debuginfo=1 "$input" "${dep[@]}" --extern nazo_state="$lib" --cfg native_only -o "$dst"
    done
    bin/$a/oracle "$a" >"out/oracle-$a.jsonl"
    test "$(wc -l <"out/oracle-$a.jsonl")" = 24
    for w in mixed-16-256 binary-64-512 plain-1-1;do printf 'go\nverify\n'| A_CPUS=144,146 wide/bin/$a/embedded-native native "$w" 2 64 256 > /dev/null;done
    echo 0 >ok-$a
    date -u
done
test "$(cat built)" = 0
sha256sum --quiet -c out/links.txt
sha256sum bin/*/oracle wide/bin/*/embedded-native *.sh *.rs *.py *.md wide/embedded.rs out/plan.txt wide/out/plan.txt >out/control.txt
echo 0 >passed
