#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_COMPENSATION_COST H_PROFILE_FD
test "$(cat built-anchor)" = 0
test "$(cat built-local)" = 0
test ! -e out/links.txt
mkdir -p bin tcp/bin
cp ../sample29/{embedded.rs,cases.py,window.py} .
cp -r ../sample29/j8 .
cp ../memory_wire.py .
cp ../tcp/run.py tcp/
cp ../sample29/out/base.{id,tree} out/
ln -s ../base base
ln -s ../../sample29/bin/base bin/base
ln -s ../../base/target-builtin/release/nazo-state-server tcp/bin/base
cmp {local,anchor}/Cargo.lock
for arm in anchor local base;do
    python3 -B identity.py "$arm"|cmp - out/$arm.tree
    if test "$arm" = base;then
        cmp bin/base/embedded-native ../sample29/bin/base/embedded-native
        continue
    fi
    libs=$arm/target-builtin/release/build
    lib=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')
    test -f "$lib"
    dep=()
    while read -r p;do dep+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
    args=(--edition=2024 -C opt-level=3 -C codegen-units=1 -C lto=thin -C debuginfo=1)
    mkdir "bin/$arm"
    ln -s "../../$arm/target-builtin/release/nazo-state-server" tcp/bin/$arm
    rustc "${args[@]}" embedded.rs "${dep[@]}" --extern nazo_state="$lib" --cfg native_only -o bin/$arm/embedded-native
    rustc "${args[@]}" j8/watch8.rs "${dep[@]}" --extern nazo_state="$lib" -o bin/w8-$arm
    cfg=()
    if test "$arm" = local;then cfg=(--cfg new_api);fi
    rustc "${args[@]}" "${cfg[@]}" levels.rs "${dep[@]}" --extern nazo_state="$lib" -o bin/levels-$arm
    sha256sum "$lib" "$arm/target-builtin/release/nazo-state-server" bin/$arm/embedded-native bin/w8-$arm bin/levels-$arm >out/$arm.id
    readelf -n bin/$arm/embedded-native "$arm/target-builtin/release/nazo-state-server" bin/w8-$arm bin/levels-$arm|grep 'Build ID' >>out/$arm.id
    date -u
done
ln -s anchor bin/self
ln -s anchor bin/parent
ln -s anchor tcp/bin/self
ln -s w8-anchor bin/w8-self
ln -s levels-anchor bin/levels-self
python3 -B vary.py
rustc --edition=2024 -O tcp/client.rs -o tcp/client
python3 -B plan.py >out/plan.txt
test "$(wc -l <out/plan.txt)" = 432
sha256sum tcp/bin/* tcp/{client,run.py,client.rs} bin/*/embedded-native bin/{levels,w8}-* anchor.sh prepare.sh guard.sh link.sh time.sh gate.sh build.sh wire.py identity.py vary.py capacity.py plan.py embedded.rs levels.rs cases.py window.py memory_wire.py j8/watch8.rs j8/s8.py SCOPE.md out/plan.txt >out/links.txt
readelf -n tcp/client|grep 'Build ID' >out/client.id
cmp bin/{anchor,self}/embedded-native
cmp tcp/bin/{anchor,self}
echo 0 >linked
date -u
