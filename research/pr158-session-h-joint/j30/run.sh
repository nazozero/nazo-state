#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_COMPENSATION_COST
test ! -e out
test "$(cat ../sample29/timed)" = 0
mkdir bin out
cp ../sample29/{window.py,cases.py,embedded.rs,identity.py} .
cp -r ../sample29/j8 .
(cd ../sample29;sha256sum --quiet -c out/links.txt)
cp ../sample29/out/base.id out/
cp ../sample29/out/local.id out/orig.id
ln -s ../../sample29/bin/local bin/orig
ln -s ../../sample29/bin/base bin/base
ln -s local bin/parent
ln -s local bin/self
python3 -B plan.py >out/plan.txt.tmp
sha256sum out/plan.txt.tmp >out/planned.txt
mv out/plan.txt.tmp out/plan.txt
sha256sum *.rs *.py *.sh *.md >out/setup.txt
(rustc -Vv;grep Cpus_allowed_list /proc/self/status) >out/host.txt
date -u
for a in local slim skip bare;do
    mkdir "$a"
    tar -C ../acc28/local --exclude='target*' -cf - .|tar -C "$a" -xf -
    python3 -B change.py "$a"
    python3 -B identity.py "$a"|tee out/"$a".tree
    if test "$a" = local;then cmp out/local.tree ../acc28/out/local.tree;fi
    cmp "$a"/Cargo.lock ../acc28/local/Cargo.lock
    (cd "$a"; CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release --lib -j5 -p nazo-state --no-default-features --features fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector) >out/"$a".log 2>&1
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
bash time.sh
