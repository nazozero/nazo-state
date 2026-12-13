#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR H_REGISTER H_PROFILE_FD H158_OBS H_FOCUS
test "$(cat ../hold35/rc)" = 0
test ! -e out
mkdir -p out {on,off}/{bin,out}
cp ../hold35/out/{checked-reuse,reuse}.tree out/
(cd ../hold35;sha256sum --quiet -c out/links35.txt)
for p in on off; do
    cp ../hold35/$p/{embedded.rs,cases.py,window.py} "$p"/
    cp -r ../hold35/$p/j8 "$p"/
    ln -s ../../../hold35/$p/bin/local $p/bin/anchor
    ln -s ../../../hold35/$p/bin/anchor $p/bin/prior
    ln -s anchor $p/bin/self
    ln -s anchor $p/bin/parent
done
date -u
for a in same local;do
    mkdir "$a"
    tar -C ../hold35/reuse --exclude='target*' -cf - .|tar -C "$a" -xf -
    python3 -B ../identity.py "$a"|sed "s/^$a /reuse /"|cmp - out/reuse.tree
    if test "$a" = local;then
        python3 -B change.py "$a"
        rustfmt --edition 2024 --config skip_children=true "$a"/src/byte_memory/{mod,usage,table}.rs
    fi
    python3 -B ../identity.py "$a" >out/"$a".tree
    (cd "$a"; CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release --lib -j4 -p nazo-state --no-default-features --features fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector) >out/"$a".log 2>&1
    libs=$a/target/release/build
    lib=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')
    test -f "$lib"
    python3 -B features.py "$libs" >out/"$a"-config.txt
    dep=()
    while read -r p;do dep+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
    for p in on off;do
        mkdir $p/bin/$a
        rustc --edition=2024 -C opt-level=3 -C codegen-units=1 -C lto=thin -C debuginfo=1 $p/embedded.rs "${dep[@]}" --extern nazo_state="$lib" --cfg native_only -o $p/bin/$a/embedded-native
    done
    sha256sum "$lib" {on,off}/bin/$a/embedded-native >out/$a.id
    readelf -n {on,off}/bin/$a/embedded-native|grep 'Build ID' >>out/$a.id
    date -u
done
sha256sum {on,off}/bin/*/embedded-native >out/links.txt
echo 0 >built
date -u
