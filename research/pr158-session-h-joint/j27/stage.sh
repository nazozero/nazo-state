#!/bin/bash
# From the same iqu root after J10, J22, J24 and J25.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
test ! -e out
sed '/^mkdir coarse$/,$d' ../age24/stage.sh >anchor.sh
bash anchor.sh
ln -s ../base base
ln -s ../../base/target-builtin/release/nazo-state-server tcp/bin/base
cp ../out/base.{tree,id} out/
python3 -B identity.py base|cmp - out/base.tree
sha256sum --quiet -c <(grep -hE '^[a-f0-9]{64} ' out/{anchor,base}.id)
cp ../sq6-q/sample.rs .
mkdir full
tar -C anchor --exclude='target*' --exclude=.git -cf - .|tar -C full -xf -
python3 -B shape.py
d=crates/nazo-state-server/src
rustfmt --edition 2024 --config skip_children=true full/"$d"/{diagnostics,lib}.rs
diff -qr anchor/crates full/crates >out/diff.txt || test $? = 1
test "$(wc -l <out/diff.txt)" = 2
diff -qr anchor/src full/src
cmp anchor/Cargo.lock full/Cargo.lock
python3 -B identity.py full >out/full.tree
cat out/{anchor,base,full}.tree
( date -u; rustc -Vv; addr2line --version|head -1; grep Cpus_allowed_list /proc/self/status;head -1 /proc/sys/kernel/perf_event_paranoid;cat /sys/fs/cgroup/cpu/cpu.cfs_quota_us; command -v perf ||true ) >out/build.txt
echo 0 >staged
