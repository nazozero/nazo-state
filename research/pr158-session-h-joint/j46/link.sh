#!/bin/bash
set -euo pipefail
export CARGO_NET_OFFLINE=true RUSTUP_TOOLCHAIN=1.100.0 CARGO_INCREMENTAL=0
unset CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
test "$(cat built)" = 0
test "$(cat build.rc)" = 0
test "$(cat ../bind43/rc)" = 0
(cd ../bind43;sha256sum --quiet -c out/links43.txt)
python3 -B ../identity.py retired|cmp - out/retired.tree
grep -q '2bd674fca36e9d64799d0799785a3e24259f2c1e' out/retired.tree
head -1 out/retired.id|sha256sum --quiet -c -
test ! -e bin
mkdir bin
cp ../bind43/{traits.sh,life_link.sh,life.py,life.rs,sessions_link.sh,sessions.rs,session_panel.py} .
ln -s retired local
for p in sessions life;do
    ln -s ../../bind43/bin/$p-bound-builtin bin/$p-anchor-builtin
    ln -s ../../bind43/bin/$p-anchor-builtin bin/$p-pr-builtin
    ln -s "$p-anchor-builtin" bin/$p-self-builtin
done
bash traits.sh local >out/traits.txt
bash sessions_link.sh local builtin commands >out/sessions.id &
pid=$!
bash life_link.sh local builtin commands >out/life.id
wait "$pid"
(date -u;rustc -Vv;cargo -V;grep Cpus_allowed_list /proc/self/status;uname -r;cat /sys/fs/cgroup/cpu/cpu.cfs_quota_us;cat /proc/pressure/cpu) >out/host.txt
sha256sum *.sh *.py *.md *.rs bin/* ../identity.py retired/target-builtin/release/nazo-state-server >out/links46.txt
echo 0 >linked
