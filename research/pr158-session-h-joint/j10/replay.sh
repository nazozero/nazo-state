#!/bin/bash
# Linux. Run this from a full checkout, with a fresh output path.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD CARGO_TARGET_DIR H158_OBS
case "$1" in pu5|iqu) ;; *) exit 2;; esac
tools=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$tools" rev-parse --show-toplevel)
mkdir "$2"
cd "$2"
mkdir -p out sq6-{r1,a,m,n,q,p}
git init -q code
restore() {
    git -C code fetch --quiet --depth=1 --no-tags "$repo" "$2:refs/heads/$1"
    mkdir "$1"
    (cd "$1" && git -c core.autocrlf=false --git-dir=../code/.git --work-tree=. restore --source="$1" --worktree -- src crates Cargo.toml Cargo.lock rust-toolchain.toml tests examples tools README.md)
}
restore base 6b95449d493b72690265a5ec23ec0c7dcad1bf8e
restore anchor e7113e8e0fff408132b3a7f42cb4c810bd3e5b3b
restore read 81ffdc2fd492cc5b351e2734ef755acc2ea099bc
get() { git -C "$repo" show "$2$3" >"sq6-$1/$(basename "$3")"; }
j=160a78cd3ae315b29d0d04588828d63d54a99965:research/pr158-session-h-joint/
for file in report.py contrast.py panel.py slowreport.py controls/{sessions.rs,sessions_link.sh,session_panel.py,observe_wire.py,slowbench.py} j1/tcp/{run.py,panel2.py,client.rs};do get r1 "$j" "$file";done
get r1 8a6f777ec8c89c9632d41f7483a1a2297e66872e:research/pr158-session-h-embedded/ memory_wire.py
get p "$j" controls/counter_wire.py
get q 18ac31ce42226e04e32a0f32d15d85aecbcce5af:research/pr158-session-h/ events.rs
for f in ru_extra.rs ru_tcp.py;do get q "$j" "controls/$f";done
cp "$tools"/../j9/a/{identity.py,check-entry.py,check-entry.rs} sq6-a/
cp "$tools"/../j9/q/{binding_tests.rs,clock.rs,public.py,scheduling.py} sq6-q/
cp "$tools"/../j9/p/{reader.py,sections.py} sq6-p/
cp "$tools"/../j9/m/{identity_verb.py,client-view.py,verify-words.rs} sq6-m/
cp "$tools"/{bind.py,bound_test.rs} sq6-n/
cp "$tools"/code.py .
cp "$tools"/{stage,build,gates,check,measure,serial,build-i,serial-i}.sh .
(date -u;uname -mrs;rustc -Vv;cargo -V;lscpu;grep Cpus_allowed_list /proc/self/status) >out/env.txt
for name in anchor base read;do (cd "$name" && cargo fetch --locked --target x86_64-unknown-linux-gnu);done
echo 0 >get.rc
bash stage.sh >out/stage.txt
if [ "$1" = pu5 ];then
    taskset -c 134-191 bash build.sh base anchor read carry local joined catalog
    echo 0 >built
    taskset -c 134-191 bash gates.sh
    echo 0 >gated
    taskset -c 134-191 bash serial.sh
    python3 -B "$tools/code.py" anchor read carry local catalog joined base >out/code.jsonl
else
    sed -i 's/set(range(176,192))/{143,148,149,150}/g' tcp/run.py
    sed -i 's/(168 + t \* 2)/[143,144,146,148][t]/g' sessions.rs
    taskset -c 143-150 bash build-i.sh anchor read base carry joined
    echo 0 >built
    taskset -c 143-150 bash serial-i.sh
    python3 -B "$tools/code.py" anchor read base carry joined >out/code.jsonl
fi
