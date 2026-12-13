#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
mkdir -p out bin
prep(){
  local a=$1
  mkdir "$a"
  tar xf ../sq6-r1/head.tar.gz -C "$a"
  (cd "$a"; git apply ../../sq6-r1/control.diff; git apply ../../sq6-a/overlay.diff)
  if [ "$a" != actual ];then python3 -B ../sq6-l/publish.py "$a";fi
  cmp before.rs "$a/src/byte_memory/usage.rs"
  if [[ "$a" = pulse || "$a" = merged ]];then
      (cd "$a";git apply --exclude=src/byte_memory/usage.rs ../pock8.diff)
      python3 -B install.py "$a" fold.rs
  fi
  if [[ "$a" = pulse || "$a" = charge ]];then python3 -B new.py "$a";fi
  rustfmt --edition 2024 --config skip_children=true "$a/src/byte_memory/usage.rs"
  python3 -B ../sq6-a/identity.py "$a" >out/"$a".tree
}
build(){
  local a=$1
  (cd "$a";sha256sum Cargo.lock src/byte_memory/{access,usage}.rs
   CARGO_TARGET_DIR="$PWD/target-direct" cargo build --locked --release -j4 -p nazo-state)
  bash link.sh "$a" direct
  local libs="$a/target-direct/release/build"
  rustc --edition=2024 -C debuginfo=1 -C opt-level=3 -C codegen-units=1 -C lto=thin watch8.rs \
    $(find "$libs" -name out -type d -printf '-Ldependency=%p\n'|sort -u) \
    --extern nazo_state="$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')" -o "bin/w8-$a"
}
kids=()
for a in "$@";do
    prep "$a"
done
for a in "$@";do (build "$a") >"out/$a.log" 2>&1 & kids+=("$!");done
status=0
for k in "${kids[@]}";do wait "$k" || status=1;done
exit "$status"
