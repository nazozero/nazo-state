#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset LD_PRELOAD CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_PROFILE_FD H_REGISTER H158_OBS H_FOCUS
test "$(cat ../load39/rc)" = 0
test ! -e anchor
mkdir out bin
ln -s ../load39/anchor anchor
cp ../load39/out/anchor.{tree,id} out/
head -1 out/anchor.id|sha256sum --quiet -c -
grep -q 'b4ecf83f82b5321e2a76736a40d360cfa51e3c0d' out/anchor.tree
echo 0 >ready
bash build.sh
echo 0 >build.rc
grep -q 'c2a7d5404948fd212b568f3c05fa52ba804c327b' out/bound.tree
cp ../load39/{sessions.rs,sessions_link.sh,session_panel.py} .
cp ../load39/out/embedded-anchor.id out/
ln -s ../../load39/bin/sessions-anchor-builtin bin/sessions-anchor-builtin
head -1 out/embedded-anchor.id |sha256sum --quiet -c -
bash traits.sh anchor bound >out/traits.txt
python3 -B churn.py
bash sessions_link.sh bound builtin commands >out/embedded-bound.id
for a in anchor bound;do bash life_link.sh "$a" builtin commands >"out/churn-$a.id";done
( date -u;rustc -Vv;cargo -V;grep Cpus_allowed_list /proc/self/status;uname -r;cat /sys/fs/cgroup/cpu/cpu.cfs_quota_us;cat /proc/pressure/cpu ) >out/host.txt
sha256sum *.sh *.py *.md *.rs bin/* {anchor,bound}/target-builtin/release/nazo-state-server >out/links43.txt
echo 0 >linked
test ! -e out/short.jsonl
sha256sum --quiet -c out/links43.txt
for m in short long;do
    date -u
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$m.before
    case "$m" in
      short) n=216; python3 -B session_panel.py "$m" anchor,self,bound 6 >out/$m.jsonl;;
      long) n=108; python3 -B life.py "$m" anchor,self,bound 6 >out/$m.jsonl;;
    esac
    cat /sys/fs/cgroup/cpu/cpu.stat /proc/pressure/cpu >out/$m.after
    test "$(wc -l <out/$m.jsonl)" = "$n"
    sha256sum out/$m.jsonl
    echo 0 >"done-$m"
done
date -u
sha256sum --quiet -c out/links43.txt
echo 0 >timed
