#!/usr/bin/env bash
# Fresh Linux run. Arguments: local repository with the pinned objects, new directory, source commit.
set -euo pipefail
repo=$(git -C "$1" rev-parse --show-toplevel)
tools=$(cd "$(dirname "$0")" && pwd)
test ! -e "$2"
mkdir -p "$2"/emb/tcp/bin
cd "$2"
g() { git -C "$repo" show "$1"; }
for f in sample.rs events.rs client.rs;do g "18ac31ce42226e04e32a0f32d15d85aecbcce5af:research/pr158-session-h/$f" >"$f";done
cd emb
cp "$tools"/*.py "$tools"/*.sh "$tools"/*.rs ./
g 18ac31ce42226e04e32a0f32d15d85aecbcce5af:research/pr158-session-h/run.py >tcp/run.py
g 9079f4e972db9e905e21e6d73a80fe4fc894f740:research/pr158-session-h-cost/panel2.py >tcp/panel2.py
g f0afb579e1f6cbc8f200f729de229ac10ab45716:tools/research/pr158_native_put_entry/driver.rs >adriver.rs
export RUSTUP_TOOLCHAIN=1.100.0
rustc -O --edition 2024 ../client.rs -o tcp/client
mkdir bin
for tuple in base:6b95449d493b72690265a5ec23ec0c7dcad1bf8e head:493ae079bae68d83fcee81c67a25ab261b977554 ship:"$3";do
    a=$(cut -d: -f1 <<<"$tuple")
    git clone -q --local --no-checkout "$repo" "$a"
    git -C "$a" checkout -q --detach "$(cut -d: -f2 <<<"$tuple")"
    for m in direct builtin;do bash start.sh "$a" "$m";bash link.sh "$a" "$m";done
    bash alink.sh "$a" builtin
    if test "$a" != base;then bash alink.sh "$a" builtin commands;fi
done
# The original count-only probes came from the earlier H run. Rebuild them against head libc.
for x in events sample; do
    rustc -O --edition 2024 --crate-type cdylib "../$x.rs" --extern libc="$(find head/target-builtin/release -name 'liblibc-*.rlib' -print -quit)"
done
ln -s ../../libsample.so tcp/libsample.so
python3 affinity.py
bash accept.sh
sed '/^H_OP/,$d' check_previous.sh |bash
python3 affinity.py
python3 identity.py base head ship >identity.jsonl
python3 summarize.py pack results
echo "new receipts under $PWD"
