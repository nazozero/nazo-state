#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_COMPENSATION_COST
test "$(cat staged)" = 0
test ! -e built
sha256sum --quiet -c out/setup.txt
mkdir -p bin
date -u
(cd local; CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j5 -p nazo-state-server --bin nazo-state-server) >out/release.log 2>&1
for a in local anchor base;do
    python3 -B identity.py "$a"|cmp - out/"$a".tree
    libs=$a/target-builtin/release/build
    lib=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')
    test -f "$lib"
    dep=()
    while read -r p;do dep+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
    args=(--edition=2024 -C opt-level=3 -C codegen-units=1 -C lto=thin -C debuginfo=1)
    mkdir "bin/$a"
    rustc "${args[@]}" embedded.rs "${dep[@]}" --extern nazo_state="$lib" --cfg native_only -o bin/$a/embedded-native
    if test "$a" != base;then
        rustc "${args[@]}" j8/watch8.rs "${dep[@]}" --extern nazo_state="$lib" -o bin/w8-$a
    fi
    sha256sum "$lib" "$a/target-builtin/release/nazo-state-server" bin/$a/embedded-native >out/$a.id
    readelf -n bin/$a/embedded-native "$a/target-builtin/release/nazo-state-server"|grep 'Build ID' >>out/$a.id
    date -u
done
ln -s anchor bin/self
ln -s w8-anchor bin/w8-self
sha256sum bin/*/embedded-native bin/w8-* >out/links.txt
cmp bin/{anchor,self}/embedded-native
echo 0 >built
