#!/usr/bin/env bash
# From a full repository and a non-existing directory. Linux, Rust 1.100.0, x86_64.
set -euo pipefail
repo=$(git -C "$1" rev-parse --show-toplevel)
tools=$(cd "$(dirname "$0")" && pwd)
phase=$3
case "$phase" in
 j6)
   arms=hbase,same6,base,extent,seam,fixed
   alias=same6
   script=s6.py
   pairs=hbase/base,same6/hbase,extent/hbase,seam/hbase,fixed/hbase
   ;;
 j8)
   arms=hbase,same8,base,delta8,spill8,home8,pock8
   alias=same8
   script=s8.py
   pairs=hbase/base,same8/hbase,delta8/hbase,spill8/hbase,home8/hbase,pock8/hbase,pock8/base
   ;;
 *) exit 2;;
esac
test ! -e "$2"
mkdir -p "$2/bin" "$2/$phase"
cd "$2"
export RUSTUP_TOOLCHAIN=1.100.0 H_CORE=168 H_INIT8=1 CARGO_INCREMENTAL=0
for f in driver.rs run.py link.sh profile.py;do
  git -C "$repo" show "8a6f777ec8c89c9632d41f7483a1a2297e66872e:research/pr158-session-h-embedded/$f" >"$f"
done
git -C "$repo" show '18ac31ce42226e04e32a0f32d15d85aecbcce5af:research/pr158-session-h/sample.rs' >sample.rs
cp "$tools/$phase/$script" "$phase/"
if [ "$phase" = j8 ];then cp "$tools/j8/watch8.rs" .;fi
for a in $(echo "$arms"|tr ',' ' ');do
  if [ "$a" = "$alias" ];then ln -s hbase-direct "bin/$a-direct";continue;fi
  commit=f8528fa4f3557bde7b89352c5254baedbc622367
  if [ "$a" = base ];then commit=6b95449d493b72690265a5ec23ec0c7dcad1bf8e;fi
  git clone -q --local --no-checkout "$repo" "$a"
  git -C "$a" checkout -q --detach "$commit"
  case "$a" in base|hbase) ;; *) git -C "$a" apply --index "$tools/$phase/$a.diff";;esac
  tree=$(git -C "$a" write-tree)
  grep -q "\"arm\": \"$a\", \"tree\": \"$tree\"" "$tools/$phase/release.jsonl"
  echo "$a $tree"
  (cd "$a"; sha256sum Cargo.lock
   CARGO_TARGET_DIR="$PWD/target-direct" cargo build --locked --release -j8 -p nazo-state)
  bash link.sh "$a" direct
  if [ "$phase" = j8 ] && [ "$a" != base ];then
    libs="$a/target-direct/release/build"
    rustc --edition=2024 -C debuginfo=1 -C opt-level=3 -C codegen-units=1 -C lto=thin watch8.rs \
      $(find "$libs" -name out -type d -printf '-Ldependency=%p\n'|sort -u) \
      --extern nazo_state="$(find "$libs/nazo-state" -name 'libnazo_state-*.rlib')" -o "bin/w8-$a"
  fi
done
sha256sum bin/*-direct >"$phase/links.txt"
if [ "$phase" = j6 ];then
  PYTHONPATH=. python3 -B "$phase/$script" "$arms" direct >"$phase/screen.jsonl"
else
  ln -s w8-hbase "bin/w8-$alias"
  sha256sum bin/w8-* watch8.rs driver.rs profile.py >j8/watch-links.txt
  for f in bin/w8-*;do echo "$f";readelf -n "$f"|grep 'Build ID' || echo none;done >j8/watch-ids.txt
  PYTHONPATH=. python3 -B j8/s8.py watch hbase,same8,delta8,spill8,home8,pock8 > j8/watch.jsonl
  PYTHONPATH=. python3 -B j8/s8.py direct "$arms" > j8/screen.jsonl
  python3 -B "$tools/j8/watch.py" j8
fi
python3 -B "$tools/screen.py" "$phase" "$script" "$arms" "$pairs" "$alias"
# Diagnostics only. Uses the release server dependency for J6.
if [ "$phase" = j6 ];then
  for a in hbase base;do
    (cd "$a";CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j10 -p nazo-state-server)
    bash link.sh "$a" builtin
  done
  rustc --edition 2024 -O --crate-type cdylib sample.rs --extern libc="$(find hbase/target-builtin/release -name 'liblibc-*.rlib' -print -quit)"
  H_ITER=300000 python3 -B profile.py hbase-builtin:byte base-builtin:byte base-builtin:native hbase-builtin:native >j6/pcs.jsonl
else
  rustc --edition 2024 -O --crate-type cdylib sample.rs --extern libc="$(find hbase/target-direct/release -name 'liblibc-*.rlib' -print -quit)"
  for op in take resize;do
    H_OP=$op H_ITER=131072 python3 -B profile.py hbase-direct:byte base-direct:byte >"j8/$op-pcs.jsonl"
  done
fi
