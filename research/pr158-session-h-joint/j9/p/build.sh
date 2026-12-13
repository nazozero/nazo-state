#!/bin/bash
# Instrumentation controls and a native resource owner experiment.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_INCREMENTAL=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
mkdir -p out bin
cp ../sq6-r1/{report.py,contrast.py,observe_wire.py,memory_wire.py} .
native() {
  local a="$1" source="$2"
  mkdir "$a";tar xf "../sq6-r1/$source.tar.gz" -C "$a"
  if [[ "$a" = fold ]];then
    cmp before.rs "$a/src/byte_memory/usage.rs"
    (cd "$a";git apply --exclude=src/byte_memory/usage.rs ../pock8.diff)
    python3 -B install.py "$a" fold.rs
    rustfmt --edition 2024 --config skip_children=true "$a/src/byte_memory/usage.rs"
  fi
  (cd "$a"; sha256sum Cargo.lock src/byte_memory/mod.rs
   if [ "$a" != base ]; then sha256sum src/byte_memory/{access,usage}.rs; fi
   CARGO_TARGET_DIR="$PWD/target-direct" cargo build --locked --release -j4 -p nazo-state)
  bash link.sh "$a" direct
  if [[ "$a" != base ]]; then
    local libs="$a/target-direct/release/build"
    rustc --edition=2024 -C debuginfo=1 -C opt-level=3 -C codegen-units=1 -C lto=thin watch8.rs \
      $(find "$libs" -name out -type d -printf '-Ldependency=%p\n'|sort -u) \
      --extern nazo_state="$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')" -o "bin/w8-$a"
  fi
}
server() {
  local a="$1"
  mkdir "$a";tar xf "../sq6-r1/head.tar.gz" -C "$a"
  (cd "$a";git apply ../../sq6-r1/control.diff)
  python3 -B pull.py "$a"
  rustfmt --edition 2024 --config skip_children=true "$a"/crates/nazo-state-server/src/{diagnostics.rs,session/info.rs}
  (cd "$a";sha256sum Cargo.lock crates/nazo-state-server/src/{diagnostics.rs,session/info.rs}
   CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j6 -p nazo-state-server)
  ln -s "$PWD/$a/target-builtin/release/nazo-state-server" "bin/$a"
  sha256sum "bin/$a"; readelf -n "bin/$a" |grep 'Build ID' || echo 'no build ID'
  bash ../sq6-r1/sessions_link.sh "$a" builtin commands
}
kids=""
cp ../sq6-r1/sessions.rs .
for a in hbase head base fold;do
    source="$a"
    if [[ "$a" = hbase || "$a" = fold ]];then source=fixed;fi
    (native "$a" "$source") >"out/$a.log" 2>&1 & kids="$kids $!"
done
(server pull) >out/pull.log 2>&1 & kids="$kids $!"
status=0
for pid in $kids;do wait "$pid" || status=1;done
exit "$status"
