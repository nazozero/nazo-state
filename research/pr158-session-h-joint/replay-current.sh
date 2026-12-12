#!/usr/bin/env bash
# Usage: bash replay-current.sh FULL_REPO NEW_SCRATCH j4|j5|j7
set -euo pipefail
repo=$(git -C "$1" rev-parse --show-toplevel)
tools=$(cd "$(dirname "$0")" && pwd)
phase=$3
case "$phase" in
 j4)
   variants="base head hbase tally inline8 pack flow"
   alias=hbase
   tcp=hbase,self,base,head,tally,inline8,pack,flow
   short=hbase,self,head,tally,inline8,pack,flow
   large=hbase,self,head,inline8,pack,flow
   sessions=hbase,tally,inline8,pack,flow,head
   controls="hbase tally inline8 pack flow"
   ;;
 j5)
   variants="hbase flow neat settled awake leanlog grain"
   alias=neat
   tcp=neat,self,hbase,flow,settled,awake,leanlog,grain
   short="$tcp"
   large=neat,self,hbase,awake,leanlog,grain
   sessions=hbase,flow,neat,settled,awake,leanlog,grain
   controls="neat settled awake leanlog grain"
   ;;
 j7)
   variants="hbase neat byneed quietlane oneevent"
   alias=neat
   tcp=neat,self,hbase,byneed,quietlane,oneevent
   short="$tcp"
   large="$tcp"
   sessions=neat,byneed,quietlane,oneevent
   controls="neat byneed quietlane oneevent"
   ;;
 *) exit 2;;
esac
test ! -e "$2"
mkdir -p "$2"/{bin,j1/tcp,"$phase"/tcp/bin}
cd "$2"
export RUSTUP_TOOLCHAIN=1.100.0 H_CORE=168
for f in driver.rs run.py link.sh arun.py alink.sh memory_wire.py;do
    git -C "$repo" show "8a6f777ec8c89c9632d41f7483a1a2297e66872e:research/pr158-session-h-embedded/$f" >"$f"
done
git -C "$repo" show '18ac31ce42226e04e32a0f32d15d85aecbcce5af:research/pr158-session-h/events.rs' >events.rs
git -C "$repo" show 'f0afb579e1f6cbc8f200f729de229ac10ab45716:tools/research/pr158_native_put_entry/driver.rs' >adriver.rs
cp "$tools"/controls/{sessions.rs,sessions_link.sh,session_panel.py,observe_wire.py,jmachine.py,counter_wire.py} .
cp "$tools"/controls/{slowbench.py,tracking_load.py,tracking_wire.py,read_elf.py} .
cp "$tools"/j1/tcp/{client.rs,run.py,panel2.py} j1/tcp/
cp j1/tcp/{run.py,panel2.py} "$phase/tcp/"
rustc --edition 2024 -O j1/tcp/client.rs -o "$phase/tcp/client"
for a in $variants;do
    case "$a" in
     base) commit=6b95449d493b72690265a5ec23ec0c7dcad1bf8e;;
     head) commit=493ae079bae68d83fcee81c67a25ab261b977554;;
     *) commit=f8528fa4f3557bde7b89352c5254baedbc622367;;
    esac
    git clone -q --local --no-checkout "$repo" "$a"
    git -C "$a" checkout -q --detach "$commit"
    case "$a" in
        base|head|hbase) ;;
        neat) git -C "$a" apply --index "$tools/j5/neat.diff";;
        flow) git -C "$a" apply --index "$tools/j4/flow.diff";;
        *) git -C "$a" apply --index "$tools/$phase/$a.diff";;
    esac
    tree=$(git -C "$a" write-tree)
    grep -q "\"arm\": \"$a\", \"tree\": \"$tree\"" "$tools/$phase/release.jsonl"
    echo "$a $tree"
    (cd "$a";sha256sum Cargo.lock
     case "$a" in
       base|head) ;;
       *) cargo fmt --all -- --check
          cargo test -j4 --locked -p nazo-state-server --lib --test embedded_commands -- --test-threads=1
          cargo test -j4 --locked -p nazo-state-server --test tcp -- protocol::diagnostics:: --test-threads=1;;
     esac
     CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -j10 -p nazo-state-server)
    ln -s "../../../$a/target-builtin/release/nazo-state-server" "$phase/tcp/bin/$a"
    if [ "$a" != base ];then
        bash alink.sh "$a" builtin commands
        bash sessions_link.sh "$a" builtin commands
    fi
    case "$a" in base|head|hbase|flow) bash link.sh "$a" builtin;;esac
done
ln -s "$alias" "$phase/tcp/bin/self"
(cat events.rs; echo;cat "$tools/controls/ru_extra.rs") >hru.rs
rustc --edition 2024 -O --crate-type cdylib hru.rs --extern libc="$(find hbase/target-builtin/release -name 'liblibc-*.rlib' -print -quit)"
ln -s ../libhru.so j1/libhru.so
sha256sum bin/* "$phase"/tcp/bin/* "$phase/tcp/client" >"$phase/linked.txt"
sed "s/binary='composed'/binary='$alias'/" session_panel.py >sessions-current.py
sed "s/actual='head-builtin' if arm=='aa'/actual='$alias-builtin' if arm=='self'/" arun.py >arun-current.py
python3 -B jmachine.py ${sessions//,/ } >"$phase/machine.jsonl"
taskset -c 168-175 python3 -B observe_wire.py $controls >"$phase/oracle.jsonl"
if [ "$phase" != j7 ];then taskset -c 168-175 python3 -B memory_wire.py $controls >"$phase/wire.jsonl";fi
if [ "$phase" = j4 ];then
   python3 -B counter_wire.py check hbase tally pack flow >j4/reset.jsonl
elif [ "$phase" = j7 ];then
   sed "s/src='hbase'/src='neat'/" counter_wire.py >r7.py
   python3 -B r7.py check $controls >j7/reset.jsonl
   PYTHONPATH=. python3 -B "$tools/j7/cold7.py" neat self byneed quietlane oneevent >j7/cold.jsonl
else
   python3 -B tracking_load.py j5 neat,self,settled,awake,hbase build >j5/client-id.txt
   python3 -B read_elf.py hbase neat settled awake >j5/tracking-elf.jsonl
   taskset -c 168-175 python3 -B tracking_wire.py hbase $controls >j5/tracking.jsonl
fi
python3 -B sessions-current.py counters "$sessions" 1 >"$phase/events.jsonl"
(cd "$phase/tcp";python3 -B panel2.py "$tcp" 1 01234567) >"$phase/service.jsonl"
python3 -B sessions-current.py short "$short" 6 >"$phase/short.jsonl"
python3 -B sessions-current.py large "$large" 6 >"$phase/large.jsonl"
if [ "$phase" = j7 ];then
  python3 -B r7.py read neat self byneed quietlane oneevent >j7/read.jsonl
  python3 -B "$tools/report.py" j7 "$tcp" 01234567 1
  python3 -B "$tools/panel.py" j7 "$tcp" short large
  python3 -B "$tools/extras.py" j7 read neat,self,byneed,quietlane,oneevent
  python3 -B "$tools/contrast.py" j7 service,short,large byneed/neat,quietlane/byneed,oneevent/quietlane,oneevent/neat,oneevent/hbase cross.csv
  exit 0
fi
api=$(echo "$short"|tr ',' '\n'|sed '/^self$/!s/$/-builtin/'|paste -sd, -)
python3 -B arun-current.py "$api" commands,request 6 0.5 get,set,mixed20 >"$phase/api.jsonl"
if [ "$phase" = j4 ];then
  python3 -B counter_wire.py read hbase self tally pack flow >j4/read.jsonl
  H_INIT8=1 python3 -B run.py base,head,hbase,flow builtin core 6 2 >j4/native.jsonl
  python3 -B "$tools/extras.py" j4 read hbase,self,tally,pack,flow
  python3 -B "$tools/extras.py" j4 native base,head,hbase,flow
else
  python3 -B tracking_load.py j5 neat,self,settled,awake,hbase formal >j5/active.jsonl
  python3 -B slowbench.py j5/tcp neat,self,leanlog formal >j5/slow.jsonl
  sed "s/src='hbase'/src='neat'/" counter_wire.py >r5.py
  python3 -B r5.py read neat self flow awake >j5/read.jsonl
  python3 -B "$tools/report.py" j5 neat,self,settled,awake,hbase 012 active
  python3 -B "$tools/slowreport.py" j5 neat,self,leanlog
  python3 -B "$tools/extras.py" j5 read neat,self,flow,awake
fi
python3 -B "$tools/report.py" "$phase" "$tcp" 01234567 1
python3 -B "$tools/panel.py" "$phase" "$short" short api
python3 -B "$tools/panel.py" "$phase" "$large" large
if [ "$phase" = j5 ];then
  python3 -B "$tools/contrast.py" j5 service,short,large,api,active neat/hbase,awake/hbase,awake/settled cross.csv
fi
