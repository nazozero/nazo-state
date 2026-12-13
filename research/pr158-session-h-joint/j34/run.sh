#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_COMPENSATION_COST
test ! -e out
test "$(cat ../fields32/timed)" = 0
mkdir bin out
cp ../cost30/{window.py,cases.py,embedded.rs,identity.py,features.py} .
cp -r ../cost30/j8 .
cp -r ../acc28/j9 .
cp ../acc28/{edge.rs,control.py} .
(cd ../cost30;sha256sum --quiet -c out/links.txt)
(cd ../sample29;sha256sum --quiet -c out/links.txt)
(cd ../fields32;sha256sum --quiet -c out/links.txt)
cp ../fields32/out/near.id out/
ln -s ../../fields32/bin/near bin/near
cp ../cost30/out/base.id ../sample29/out/anchor.id out/
cp ../cost30/out/slim.id out/local.id
ln -s ../../cost30/bin/slim bin/local
ln -s ../../sample29/bin/anchor bin/anchor
ln -s ../../sample29/bin/base bin/base
ln -s local bin/parent
ln -s local bin/self
python3 -B plan.py >out/plan.txt.tmp
sha256sum out/plan.txt.tmp >out/planned.txt
mv out/plan.txt.tmp out/plan.txt
sha256sum *.rs *.py *.sh *.md >out/setup.txt
(rustc -Vv;grep Cpus_allowed_list /proc/self/status) >out/host.txt
date -u
for a in local near away book first;do
    mkdir "$a" "ctrl$a"
    if test "$a" = local;then src=../cost30/slim;else src=../fields32/near;fi
    tar -C "$src" --exclude='target*' -cf - .|tar -C "$a" -xf -
    if test "$a" != local && test "$a" != near;then python3 -B change.py "$a";fi
    python3 -B identity.py "$a"|tee out/"$a".tree
    if test "$a" = local;then sed 's/^slim /local /' ../cost30/out/slim.tree|cmp out/local.tree -;fi
    if test "$a" = near;then cmp out/near.tree ../fields32/out/near.tree;fi
    cmp "$a"/Cargo.lock ../acc28/local/Cargo.lock
    tar -C "$a" -cf - .|tar -C "ctrl$a" -xf -
    sed "s|control/src|ctrl$a/src|g" control.py|python3 -B -
    printf '\n' >>"ctrl$a/src/byte_memory/usage.rs"
    printf '\n' >>"ctrl$a/src/byte_memory/table/compact.rs"
    case "$a" in
        book|first) sed 's/b\.allocated\.payload/bank.time.allocated.payload/g' shape.rs ;;
        *) cat shape.rs ;;
    esac >>"ctrl$a/src/byte_memory/table/compact.rs"
    cat layout.rs >>"ctrl$a/src/byte_memory/usage.rs"
done
for a in away book first;do
    (cd "ctrl$a";export CARGO_TARGET_DIR="$PWD/target" CARGO_PROFILE_TEST_DEBUG=0
     cargo test --locked -j3 -p nazo-state --lib --no-default-features --features fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector -- --test-threads=2
     cargo test --locked -j3 -p nazo-state --lib --no-default-features --features fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector probe_ -- --nocapture --test-threads=1
    ) >out/"$a"-guard.log 2>&1
    echo "$a" >>out/locations.txt
    grep -E 'owner shard=|bank value=' out/"$a"-guard.log >>out/locations.txt
    date -u
done
echo 0 >checked
for a in away book first; do
    (cd "$a"; CARGO_TARGET_DIR="$PWD/target" cargo build --locked --release --lib -j3 -p nazo-state --no-default-features --features fixed-clock,json,key-watch,persistence,probabilistic,replication,search,timeseries,vector) >out/"$a".log 2>&1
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
