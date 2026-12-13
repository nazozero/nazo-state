#!/bin/bash
set -euo pipefail
test ! -e out
export RUSTUP_TOOLCHAIN=1.100.0
mkdir out
for a in a common drivers;do tar xzf $a.tar.gz;done
cp ../identity.py .
ln -s ../base base
ln -s ../anchor anchor
for a in anchor base;do
    python3 -B identity.py "$a" | tee out/"$a".tree|cmp - ../out/"$a".tree
    (cd ..; head -1 out/"$a".id|sha256sum --quiet -c -)
done
cp tools/research/pr158_a_resume/embedded.rs .
cp research/pr158-session-a/resume2-20261213/view-measure.py window.py
sed -i 's/\r$//' j8/* j9/p/proof.rs
mkdir local
tar -C anchor --exclude='target*' --exclude=.git -cf - .|tar -C local -xf -
(cd local;git apply --exclude=src/byte_memory/usage.rs ../j8/pock8.diff)
python3 -B change.py local
rustfmt --edition 2024 --config skip_children=true local/src/byte_memory/usage.rs
cmp local/Cargo.lock anchor/Cargo.lock
python3 -B identity.py local >out/local.tree
sha256sum local/Cargo.lock embedded.rs identity.py window.py change.py prepare.sh j8/* j9/p/proof.rs *.tar.gz >out/setup.txt
(rustc -Vv; grep Cpus_allowed_list /proc/self/status;uname -r;cat /sys/fs/cgroup/cpu/cpu.cfs_quota_us) >out/host.txt
cat out/*.tree
echo 0 >staged
