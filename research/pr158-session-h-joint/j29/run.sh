#!/bin/bash
set -euo pipefail
test ! -e out
test "$(cat ../acc28/timed)" = 0
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_COMPENSATION_COST
mkdir bin out
for a in anchor local base;do ln -s ../acc28/"$a" "$a";done
cp ../acc28/{identity.py,window.py,cases.py} .
cp -r ../acc28/j8 .
tar xzf driver.tar.gz
file=research/pr158-session-a/resume-20261213/embedded-sampled.rs
test "$(git hash-object "$file"|cut -c1-7)" = ce2db99
cp "$file" embedded.rs
sha256sum embedded.rs window.py identity.py cases.py run.sh SCOPE.md >out/setup.txt
(rustc -Vv;grep Cpus_allowed_list /proc/self/status) >out/host.txt
date -u
for a in local anchor base;do
    python3 -B identity.py "$a"|tee out/"$a".tree|cmp - ../acc28/out/"$a".tree
    head -2 ../acc28/out/"$a".id |sha256sum --quiet -c -
    libs=$a/target-builtin/release/build
    lib=$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')
    test -f "$lib"
    dep=()
    while read -r p;do dep+=(-L "dependency=$p");done < <(find "$libs" -name out -type d|sort -u)
    mkdir "bin/$a"
    rustc --edition=2024 -C opt-level=3 -C codegen-units=1 -C lto=thin -C debuginfo=1 embedded.rs "${dep[@]}" --extern nazo_state="$lib" --cfg native_only -o bin/$a/embedded-native
    sha256sum "$lib" bin/$a/embedded-native >out/$a.id
    readelf -n bin/$a/embedded-native|grep 'Build ID' >>out/$a.id
done
ln -s anchor bin/self
ln -s anchor bin/parent
sha256sum bin/*/embedded-native >out/links.txt
python3 -B cases.py "$1" plan >out/plan.txt
cmp out/plan.txt ../acc28/out/plan.txt
echo 0 >built
date -u
cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/short.before
python3 -B cases.py "$1" native >out/short.jsonl
cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/short.after
test "$(wc -l <out/short.jsonl)" = 192
sha256sum out/short.jsonl
echo 0 >done-short
echo 0 >timed
date -u
