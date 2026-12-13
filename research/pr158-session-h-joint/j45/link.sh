#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
case "$1" in pu5) pr=../acct43;;iqu) pr=../load39;;*) exit 2;;esac
test "$(cat "$pr"/rc)" = 0
test "$(cat ../delta40/rc)" = 0
(cd ../joint33;sha256sum --quiet -c out/links.txt)
(cd ../hold35;sha256sum --quiet -c out/links35.txt)
(cd ../delta40;sha256sum --quiet -c out/links40.txt)
mkdir -p out bin/pr
cp ../joint33/{embedded.rs,cases.py,window.py} .
cp -r ../joint33/j8 .
cmp ../delta40/off/embedded.rs embedded.rs
cmp ../hold35/off/embedded.rs embedded.rs
cp "$pr"/out/anchor.tree out/pr.tree
cp "$pr"/out/anchor.id out/pr.id
cp ../joint33/out/base.tree out/base.tree
cp ../joint33/out/local.tree out/roll.tree
cp ../hold35/out/reuse.tree out/reuse.tree
cp ../delta40/out/delta.tree out/local.tree
ln -s ../../joint33/bin/base bin/base
ln -s base bin/parent
ln -s base bin/self
ln -s ../../joint33/bin/local bin/roll
ln -s ../../hold35/off/bin/local bin/reuse
ln -s ../../delta40/off/bin/local bin/local
for pair in "pr $pr/anchor" "base ../joint33/base" "roll ../joint33/local" "reuse ../hold35/reuse" "local ../delta40/delta"; do
    read -r a d <<<"$pair"
    python3 -B ../identity.py "$d" |cut -d' ' -f2-|cmp - <(cut -d' ' -f2- "out/$a.tree")
    libs=$d/target-builtin/release/build
    lib=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')
    test -f "$lib"
    if test "$a" = pr; then
        deps=()
        while read -r p;do deps+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
        rustc --edition=2024 -C opt-level=3 -C codegen-units=1 -C lto=thin -C debuginfo=1 embedded.rs "${deps[@]}" --extern nazo_state="$lib" --cfg native_only -o bin/pr/embedded-native
    fi
    sha256sum "$lib" "$d/target-builtin/release/nazo-state-server" "$d/Cargo.lock" "bin/$a/embedded-native" >"out/measured-$a.id"
    readelf -n "bin/$a/embedded-native" |grep 'Build ID' >>"out/measured-$a.id"
done
( date -u; rustc -Vv; cargo -V; uname -r; grep Cpus_allowed_list /proc/self/status; grep -m1 'model name' /proc/cpuinfo; cat /sys/fs/cgroup/cpu/cpu.cfs_{quota,period}_us;cat /sys/fs/cgroup/memory/memory.limit_in_bytes; cat /proc/pressure/cpu ) >out/host.txt
python3 -B plan.py >out/plan.txt
test "$(wc -l <out/plan.txt)" = 576
sha256sum bin/*/embedded-native *.py *.rs *.sh *.md out/plan.txt ../identity.py >out/links45.txt
echo 0 >linked
