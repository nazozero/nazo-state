#!/usr/bin/env bash
# One default release per source. Start while the separate benchmark is compiling,
# never measure during a build. Unique target and output paths per arm.
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true
unset CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS
mkdir -p bin tcp/bin out
cp ../sq6-r1/{sessions.rs,sessions_link.sh,session_panel.py,run.py,observe_wire.py,slowbench.py,report.py,slowreport.py,contrast.py,panel.py,memory_wire.py} .
cp ../sq6-r1/{run.py,panel2.py} tcp/
cp ../sq6-r1/tcp/client tcp/
function compile_arm {
    local a=$1
    local h=$a/target-builtin/release/nazo-state-server
    echo "start $a $(date -u)"
    (cd "$a"; CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -p nazo-state-server -j5)
    ln -sf "../../$h" "tcp/bin/$a"
    { sha256sum "$a/Cargo.lock" "$h"; readelf -n "$h" |grep 'Build ID' || echo 'build id missing'; } >out/"$a".id
    bash sessions_link.sh "$a" builtin commands >>out/"$a".id
    echo "built $a $(date -u)"
}
for a in "$@";do
    mkdir "$a"
    tar xf ../sq6-r1/fixed.tar.gz -C "$a"
    case "$a" in
        meter) python3 -B meter.py "$a";;
        front) (cd "$a"; python3 -B ../front9.py);;
        owner) python3 -B resident.py "$a";;
        thread) (cd "$a";git apply --check ../thread.diff;git apply ../thread.diff);;
        *) exit 2;;
    esac
    (cd "$a"; rustfmt --config skip_children=true --edition 2024 crates/nazo-state-server/src/{diagnostics.rs,lib.rs,embedded.rs,session.rs,diagnostics/cpu.rs};sha256sum crates/nazo-state-server/src/{diagnostics.rs,lib.rs,embedded.rs,session.rs,diagnostics/cpu.rs} >../out/"$a".sha)
done
kids=()
for a in "$@";do
    (compile_arm "$a") >"out/$a.log" 2>&1 & kids+=("$!")
done
status=0
for pid in "${kids[@]}";do wait "$pid" || status=1;done
exit "$status"
