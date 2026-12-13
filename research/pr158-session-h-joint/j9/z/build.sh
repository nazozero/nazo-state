#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR H_COMPENSATION_COST LD_PRELOAD
mkdir -p out bin
cp ../sq6-x/{driver.rs,link.sh,watch.py,watch8.rs,screen.py,proof.rs,s8.py,run.py,report.py,contrast.py} .
for a in exact pulse;do
    ln -s "../../sq6-x/bin/$a-direct" "bin/$a-direct"
    ln -s "../../sq6-x/bin/w8-$a" "bin/w8-$a"
done
ln -s exact-direct bin/repeat-direct
ln -s w8-exact bin/w8-repeat
# Same native source and driver. No server in this control.
sed -n '/^build(){/,/^}/p' ../sq6-x/build.sh >link-one.sh
source link-one.sh
make_one(){
    local a=$1
    mkdir "$a"
    tar -C ../sq6-x/pulse --exclude='target*' -cf - . | tar xf - -C "$a"
    python3 -B layout.py "$a"
    rustfmt --edition 2024 --config skip_children=true "$a"/src/byte_memory/usage.rs
    python3 -B ../sq6-a/identity.py "$a" >out/"$a".tree
    build "$a"
    mkdir "test-$a"
    tar -C "$a" --exclude='target*' -cf - . | tar xf - -C "test-$a"
    cat proof.rs >>"test-$a"/src/byte_memory/usage.rs
    (cd "test-$a";cargo test --locked -j4 -p nazo-state --lib --test byte_memory --test compact_refill --test ttl -- --test-threads=2)
}
kids=()
for a in gap hint both;do
    (make_one "$a") >"out/$a.log" 2>&1 &kids+=("$!")
done
ret=0
for pid in "${kids[@]}";do wait "$pid" || ret=1;done
exit "$ret"
