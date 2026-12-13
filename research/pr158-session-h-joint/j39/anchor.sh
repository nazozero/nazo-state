#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
test "$(cat ../joint33/rc)" = 0
test ! -e anchor
mkdir -p out anchor
python3 -B ../identity.py ../joint33/anchor|cut -d' ' -f2-|cmp - <(cut -d' ' -f2- ../joint33/out/anchor.tree)
tar -C ../joint33/anchor --exclude='target*' -cf - . | tar -C anchor -xf -
tar -C anchor -xzf delta.tar.gz
python3 -B ../identity.py anchor|tee out/anchor.tree
grep -qx 'anchor 75e65c80a9044fedb91ba505484113e3cbda616c b4ecf83f82b5321e2a76736a40d360cfa51e3c0d a11a71c3ba44b6b0da5b1b14b336c277360ac038' out/anchor.tree
( date -u;rustc -Vv;cargo -V;grep Cpus_allowed_list /proc/self/status;uname -r;cat /sys/fs/cgroup/cpu/cpu.cfs_quota_us;cat /proc/pressure/cpu ) >out/host.txt
sha256sum delta.tar.gz anchor.sh ../identity.py anchor/{Cargo.toml,Cargo.lock,rust-toolchain.toml} >out/inputs.txt
date -u
echo 0 >ready
(cd anchor; CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j5 -p nazo-state-server --bin nazo-state-server) >out/anchor-release.log 2>&1
python3 -B ../identity.py anchor|cmp - out/anchor.tree
s=anchor/target-builtin/release/nazo-state-server
sha256sum "$s" >out/anchor.id
readelf -n "$s"|grep 'Build ID' >>out/anchor.id
echo 0 >built
date -u
