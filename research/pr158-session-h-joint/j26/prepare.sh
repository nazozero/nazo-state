#!/bin/bash
set -euo pipefail
test ! -e out
export RUSTUP_TOOLCHAIN=1.100.0
unset LD_PRELOAD RUSTFLAGS CARGO_ENCODED_RUSTFLAGS H_COMPENSATION_COST
mkdir out bin
cp ../usage/{driver.rs,link.sh,identity.py,proof.rs,j9/p/install.py,j8/pock8.diff,before.rs,cases.py,watch8.rs,run.py} .
for a in exact gap;do
    ln -s ../usage/"$a" "$a"
    python3 -B identity.py "$a" |tee out/"$a".tree|cmp - ../usage/out/"$a".tree
done
cmp before.rs exact/src/byte_memory/usage.rs
for a in exact repeat gap;do
    for b in "bin/w8-$a" "bin/$a-direct";do
        ln -s ../../usage/"$b" "$b"
        grep -F "  $b" ../usage/out/links.txt|sha256sum --quiet -c -
    done
    readelf -n bin/"$a"-direct bin/w8-"$a"|grep 'Build ID' >out/"$a".id
done
mkdir scan
tar -C exact --exclude='target*' --exclude=.git -cf - .|tar -C scan -xf -
(cd scan;git apply --exclude=src/byte_memory/usage.rs ../pock8.diff)
python3 -B install.py scan scan.rs
rustfmt --edition 2024 --config skip_children=true scan/src/byte_memory/usage.rs
cmp scan/Cargo.lock exact/Cargo.lock
python3 -B identity.py scan >out/scan.tree
mkdir test-scan
tar -C scan -cf - .|tar -C test-scan -xf -
python3 -B control.py
(sha256sum scan/Cargo.lock *.py *.rs *.sh *.md *.diff; rustc -Vv;grep Cpus_allowed_list /proc/self/status) >out/inputs.txt
cat out/*.tree
echo 0 >staged
