#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
mkdir -p bin out
cp ../sq6-x/{driver.rs,link.sh,screen.py,s8.py,run.py,report.py,contrast.py} .
build(){
   local a=$1
   python3 -B ../sq6-a/identity.py "$a" >"out/$a.tree"
   (cd "$a";sha256sum Cargo.lock;CARGO_TARGET_DIR="$PWD/target-direct" cargo build -j4 --locked --release -p nazo-state)
   bash link.sh "$a" direct
   (cd "$a";cargo test --locked -j4 -p nazo-state --lib -- --test-threads=3; cargo test --locked -j4 -p nazo-state --lib --all-features -- byte_memory:: --test-threads=3)
}
kids=()
for a in "$@";do (build "$a") >"out/$a.log" 2>&1 & kids+=("$!");done
rc=0
for p in "${kids[@]}";do wait "$p"||rc=1;done
exit "$rc"
