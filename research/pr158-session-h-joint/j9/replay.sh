#!/bin/bash
# From the fresh output of setup.py on the recorded CPU layout.
# Uses each directory once. Independent of A's worktree, no network services besides loopback.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR H158_OBS H_COMPENSATION_COST LD_PRELOAD
cd "$(dirname "$0")"
ok(){ local f=$1;shift;"$@";echo 0 >"$f"; }
stage() {
    local a=$1
    mkdir "$a"
    tar xf ../sq6-r1/head.tar.gz -C "$a"
    (cd "$a";git apply ../../sq6-r1/control.diff;git apply ../../sq6-a/overlay.diff)
    if [ "$a" != actual ];then python3 -B ../sq6-l/publish.py "$a";fi
}
r1(){
    cd sq6-r1
    # Preserve the layout of the measurement driver. Apply the final affinity
    # before linking, rather than replaying the historical pause mid-build.
    sed '/^cp panel2.py run.py tcp\/$/a python3 -B ../sq6-q/scheduling.py tcp/run.py; python3 -B ../sq6-p/placement.py service' bench.sh >run-all.sh
    grep -q scheduling.py run-all.sh
    ok finished bash run-all.sh 168,170,172,174 "$(seq -s, 176 191)"
}
p(){
    cd sq6-p
    python3 -B placement.py native
    mkdir -p out
    ok built bash build.sh
    ok qualified bash correct.sh
    bash native.sh
}
l(){
    cd sq6-l
    # Reuse the previously checked source delta. Independent frozen clock
    # interleaving reproducer lives under ../access-clock on the H branch.
    mkdir -p out lru bin
    tar xf ../sq6-r1/head.tar.gz -C lru
    (cd lru;git apply ../../sq6-r1/control.diff)
    python3 -B publish.py lru
    cp ../sq6-r1/sessions.rs .
    (cd lru
        cargo fmt --all -- --check
        cargo test --locked -j4 -p nazo-state --lib --test byte_memory
        CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --release --locked -j6 -p nazo-state-server)
    ln -s ../lru/target-builtin/release/nazo-state-server bin/lru
    bash ../sq6-r1/sessions_link.sh lru builtin commands
}
query(){
    cd sq6-p
    sed -i 's/{168,170,172,174}/{32,34,36,38}/;s/{176,177,178,179}/{40,41,42,43}/' counter_wire.py
    ok wire-pass bash check-real.sh
    bash timing.sh
}
reader(){
    cd sq6-p
    python3 -B reader.py count >out/read/read-counter.jsonl
    python3 -B reader.py timed >out/read/long.jsonl
}
q(){
    cd sq6-q
    ok built bash build.sh meter thread owner front
    ok tested bash test.sh fixed leaf thread owner front
    bash events.sh prepare
    bash release-checks.sh
    # The original noisy region was used only by the first diagnostic ladder.
    # Default replay uses the agreed placement for the diagnostic cross-check.
    cp ../sq6-r1/tcp/run.py tcp/run.py
    cp tcp/run.py run.py
    mkdir -p out/scope
    python3 -B states.py >out/scope/states.jsonl
    mkdir -p out/nontime
    python3 -B ru13.py meter thread owner front >out/nontime/first.jsonl
    for a in all dup noCPU noHist noStats noProbe noScope flag;do
        H158_OBS="$a" python3 -B emb13.py counters meter 1|sed "s/\"meter\"/\"$a\"/g"
    done >out/nontime/scope.jsonl
    # The 8-arm diagnostic ladder itself need not be run twice.
    ladder=all,dup,noCPU,noHist,noStats,noProbe,noScope,flag
    sed -n '/^python3 -B measure.py service/,$p' ladder.sh >validate-ladder.sh
    d=out/scope
    source validate-ladder.sh
    bash replay.sh
}
x(){
    cd sq6-x
    cp ../sq6-p/{link.sh,watch.py,watch8.rs,driver.rs,fold.rs,run.py,install.py,before.rs,pock8.diff,screen.py,proof.rs,report.py,contrast.py,s8.py} .
    ok built bash build.sh actual exact merged pulse charge
    ok ready bash qualify.sh
    bash measure.sh
}
y(){
    cd sq6-y
    for arm in narrow debit;do
        stage "$arm"
        python3 -B narrow.py "$arm"
        (cd "$arm";cargo fmt --all)
    done
    ok built bash build.sh narrow debit
    ok ctrl bash control.sh exact narrow debit
    bash measure.sh
}
a(){
    cd sq6-a
    for arm in actual exact threaded borrow bound;do
        stage "$arm"
        if [[ "$arm" = threaded || "$arm" = bound ]];then (cd "$arm";git apply ../../sq6-q/thread.diff);fi
        if [[ "$arm" = borrow || "$arm" = bound ]];then
          python3 -B bound.py "$arm"
          (cd "$arm";rustfmt --edition 2024 --config skip_children=true crates/nazo-state-server/src/{lib,engine,embedded,diagnostics,search_cluster,timeseries_cluster}.rs)
        fi
    done
    ok first-built bash release.sh actual exact threaded
    ok bound-built bash release.sh bound
    ok borrow-built bash release.sh borrow
    (cd bound;CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 cargo test -j5 --locked -p nazo-state-server --lib --test embedded_commands -- --test-threads=3)
    echo 0 >out/correct-bound.rc
    ok checked bash gates.sh
    ok qualified bash gate-release.sh
    ok proof bash proof.sh exact borrow
    bash timing.sh
}
diagnose(){
    cd sq6-a
    bash diagnose.sh count
    bash diagnose.sh profile
}
m(){
    cd sq6-m
    bash stage.sh anchor read catalog combine
    ok built bash build.sh
    ok qualified bash validate.sh
    ok timed bash measure.sh
}
z(){
    cd sq6-z
    # Built by m. Distinguish a warmed direct writer from one entering cold.
    if [ "$(cat built)" != 0 ]; then
        bash two-paths.sh
        echo 0 >built
    fi
    ok timed bash measure.sh
}
for job in "$@";do
    case "$job" in
       r1|p|l|query|reader|q|x|y|a|diagnose|m|z) ("$job");;
       *) echo "Unknown suite $job" >&2;exit 2;;
    esac
done
