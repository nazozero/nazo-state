#!/bin/bash
set -euo pipefail
while ! test -s ../frame/timed; do sleep 15; done
test "$(cat ../frame/timed)" = 0
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR H_COMPENSATION_COST LD_PRELOAD
build(){
    local a=$1
    python3 -B identity.py "$a" |cmp - out/"$a".tree
    (cd "$a"; CARGO_TARGET_DIR="$PWD/target-direct" cargo build --locked --release -j4 -p nazo-state)
    bash link.sh "$a" direct
    if [ "$a" != base ];then
        local libs="$a/target-direct/release/build"
        rustc --edition=2024 -C debuginfo=1 -C opt-level=3 -C codegen-units=1 -C lto=thin watch8.rs \
          $(find "$libs" -name out -type d -printf '-Ldependency=%p\n'|sort -u) \
          --extern nazo_state="$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')" -o "bin/w8-$a"
    fi
    python3 -B identity.py "$a" |cmp - out/"$a".tree
}
control(){
    local a=$1
    mkdir "test-$a"
    tar -C "$a" --exclude='target*' -cf - . |tar -C "test-$a" -xf -
    cat proof.rs >>"test-$a/src/byte_memory/usage.rs"
    # A warm direct hint can use the primary; force a separate cold writer as well.
    if [[ "$a" = both || "$a" = hint ]];then
        python3 -B exercise.py "$a" "test-$a/src/byte_memory/usage.rs"
    fi
    (cd "test-$a";cargo test --locked -j3 -p nazo-state --lib --test byte_memory --test compact_refill --test ttl -- --test-threads=2)
}
date -u
kids=()
for a in exact pulse gap hint both base;do (build "$a") >"out/release-$a.log" 2>&1 &kids+=("$!");done
for a in pulse gap hint both;do (control "$a") >"out/check-$a.log" 2>&1 &kids+=("$!");done
status=0
for p in "${kids[@]}";do wait "$p" || status=1;done
echo "$status" >built
test "$status" = 0
ln -s exact-direct bin/repeat-direct
ln -s w8-exact bin/w8-repeat
sha256sum bin/* cases.py watch8.rs driver.rs run.py >out/links.txt
for f in bin/*;do echo "$f";readelf -n "$f"|grep 'Build ID'||echo none;done >out/ids.txt
date -u
bash time.sh
echo 0 >timed
