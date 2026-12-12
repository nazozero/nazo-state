#!/usr/bin/env bash
# Fresh Linux run: repo empty-dest source-SHA [H4-SHA] for H1/H2 or H3+H4.
# For H4+H5 use repo empty-dest H4-SHA H5-SHA ledger.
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
sources=(base:6b95449d493b72690265a5ec23ec0c7dcad1bf8e head:493ae079bae68d83fcee81c67a25ab261b977554)
if [[ $# == 5 && $5 == ledger ]];then
    sources+=(carry:"$3" ledger:"$4")
else
    sources+=(ship:"$3")
    if [[ $# == 4 ]];then
        sources+=(stable:a89952fb1ddbe5251979aca60f5b390388ad8534 carry:"$4")
    fi
fi
for tuple in "${sources[@]}";do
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
ln -s ../libsample.so tcp/libsample.so
if [[ $# == 5 && $5 == ledger ]];then
    cp pressure.py tcp/
    cp "$tools"/probes/{owner_pair.py,usage_live.rs,meter_link.sh,live_link.sh} .
    python3 path_control.py make
    for a in head carry ledger;do bash path_link.sh "$a" builtin;done
    for a in carry ledger;do
        bash meter_link.sh "$a" builtin
        bash live_link.sh "$a" builtin
    done
    bash check_link.sh ledger builtin
    python3 -B getdel_check.py ledger
    python3 identity.py base head carry ledger >identity.jsonl
    export H_CORE=168
    python3 affinity.py
    bash accept.sh ledger
    python3 -B summarize.py pack4 results
    (cd tcp; python3 -B pressure.py >../pressure.jsonl)
    python3 -B path_control.py head,aa,carry,ledger 6 >path-r4.jsonl
    python3 -B owner_pair.py base:builtin,head:builtin,aa:builtin,carry:builtin,ledger:builtin >owner-r4.jsonl
    for r in {0..5};do
        order="carry ledger"; if ((r%2));then order="ledger carry";fi
        for a in $order;do taskset -c 168 bin/usage-$a "$a" "$r";done
    done >full-read.jsonl
    for r in {0..5};do
        order="carry ledger"; if ((r%2));then order="ledger carry";fi
        for n in 0 1 2;do
            for a in $order;do timeout 60 taskset -c 168,170,172 bin/live-$a "$a" "$r" "$n";done
        done
    done >full-live.jsonl
    python3 affinity.py
    python3 -B extra.py .
elif [[ $# == 4 ]];then
    cp "$tools"/probes/owner_pair.py .
    python3 path_control.py make
    for a in head stable ship carry;do bash path_link.sh "$a" builtin;done
    for a in head ship carry;do bash check_link.sh "$a" builtin;done
    python3 -B getdel_check.py head ship carry
    python3 identity.py base head stable ship carry >identity.jsonl
    python3 affinity.py
    bash accept.sh combined
    python3 affinity.py
    python3 summarize.py pack3 results
    H_CORE=168 python3 path_control.py head,aa,stable,ship,carry 6 |sed 's/"ship"/"relay"/g' >path-r3.jsonl
    H_CORE=168 python3 owner_pair.py base:builtin,head:builtin,aa:builtin,stable:builtin,ship:builtin,carry:builtin |sed 's/"ship"/"relay"/g' >owner-r3.jsonl
    python3 -B extra.py .
else
    bash accept.sh
    sed '/^H_OP/,$d' check_previous.sh |bash
    python3 affinity.py
    python3 identity.py base head ship >identity.jsonl
    python3 summarize.py pack results
fi
echo "new receipts under $PWD"
