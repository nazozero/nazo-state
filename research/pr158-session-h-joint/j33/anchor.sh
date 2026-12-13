#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_COMPENSATION_COST
test "$(cat ../sample29/timed)" = 0
test ! -e out
mkdir out anchor
cp ../identity.py .
tar -C ../anchor --exclude='target*' -cf - .|tar -C anchor -xf -
tar -C anchor -xzf anchor.tar.gz
cmp anchor/Cargo.lock ../anchor/Cargo.lock
python3 -B identity.py anchor|tee out/anchor.tree
grep -qx 'anchor 75e65c80a9044fedb91ba505484113e3cbda616c a932cbdc066609414c5e3116e7e3748e481665fc a11a71c3ba44b6b0da5b1b14b336c277360ac038' out/anchor.tree
(rustc -Vv;grep Cpus_allowed_list /proc/self/status;uname -r;cat /sys/fs/cgroup/cpu/cpu.cfs_quota_us) >out/host.txt
sha256sum anchor.tar.gz anchor.sh identity.py anchor/{Cargo.toml,Cargo.lock,rust-toolchain.toml} >out/inputs.txt
date -u
echo 0 >staged
(cd anchor; CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j5 -p nazo-state-server --bin nazo-state-server) >out/anchor-release.log 2>&1
python3 -B identity.py anchor|cmp - out/anchor.tree
s=anchor/target-builtin/release/nazo-state-server
sha256sum "$s" >out/anchor-release.id
readelf -n "$s"|grep 'Build ID' >>out/anchor-release.id
echo 0 >built-anchor
date -u
