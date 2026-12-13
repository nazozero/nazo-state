#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR H_REGISTER H_PROFILE_FD H158_OBS H_FOCUS
test "$(cat profile.rc)" = 0
test "$(cat ../hold35/rc)" = 0
test ! -d bin
mkdir bin
cp ../joint33/{embedded.rs,cases.py,window.py} .
cp -r ../joint33/j8 .
sed 's|../acc28/local/|../hold35/reuse/|' ../lookup34/features.py >features.py
cp ../hold35/out/{local.tree,reuse.tree} out/
(cd ../hold35;sha256sum --quiet -c out/links35.txt)
for a in main pr release prior;do
    case "$a" in main) f=base;;pr) f=pr;;release) f=local;;prior) f=anchor;;esac
    ln -s ../../hold35/off/bin/"$f" bin/"$a"
done
ln -s anchor bin/parent
ln -s anchor bin/self
date -u
for a in anchor rank decode;do
    mkdir "$a"
    tar -C ../hold35/reuse --exclude='target*' -cf - .|tar -C "$a" -xf -
    python3 -B ../identity.py "$a"|sed "s/^$a /reuse /"|cmp - out/reuse.tree
    python3 -B change.py "$a"
    case "$a" in rank) rustfmt --edition 2024 --config skip_children=true rank/src/byte_memory/mod.rs;;
     decode) rustfmt --edition 2024 --config skip_children=true decode/src/native/{mod,string}.rs;;esac
    python3 -B ../identity.py "$a" >out/"$a".tree
    (cd "$a"; CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release --lib -j4 -p nazo-state --no-default-features --features fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector) >out/"$a".log 2>&1
    libs=$a/target/release/build
    lib=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')
    test -f "$lib"
    python3 -B features.py "$libs" >out/"$a"-config.txt
    dep=()
    while read -r p;do dep+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
    mkdir "bin/$a"
    rustc --edition=2024 -C opt-level=3 -C codegen-units=1 -C lto=thin -C debuginfo=1 embedded.rs "${dep[@]}" --extern nazo_state="$lib" --cfg native_only -o bin/$a/embedded-native
    sha256sum "$lib" bin/$a/embedded-native >out/$a.id
    readelf -n bin/$a/embedded-native|grep 'Build ID' >>out/$a.id
    date -u
done
sha256sum bin/*/embedded-native >out/links.txt
echo 0 >built
date -u
