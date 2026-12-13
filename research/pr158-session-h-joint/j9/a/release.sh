#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true
unset CARGO_TARGET_DIR RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS
mkdir -p bin out tcp/bin
cp ../sq6-r1/{sessions.rs,sessions_link.sh,session_panel.py,observe_wire.py,slowbench.py,report.py,slowreport.py,contrast.py,panel.py,memory_wire.py} .
cp ../sq6-r1/tcp/{run.py,panel2.py,client} tcp/
cp ../sq6-q/public.py .
# Only the imported protocol checks are shared with Q.
sed -i 's|thread/tools/redis_compat|actual/tools/redis_compat|' public.py
for a in "$@";do
    test -d "$a"
    test ! -d "$a/target-builtin"
    python3 -B identity.py "$a" >"out/$a.tree"
    sha256sum "$a/Cargo.lock" >"out/$a.id"
done
build_arm() {
    local a=$1
    echo "start $a $(date -u)"
    (cd "$a"; CARGO_TARGET_DIR="$PWD/target-builtin" cargo build --locked --release -p nazo-state-server -j5)
    ln -s "../../$a/target-builtin/release/nazo-state-server" "tcp/bin/$a"
    { sha256sum "tcp/bin/$a"; readelf -n "tcp/bin/$a" |grep 'Build ID' || echo 'build id missing'; } >>out/"$a".id
    bash sessions_link.sh "$a" builtin commands >>out/"$a".id
    echo "built $a $(date -u)"
}
kids=()
for a in "$@";do
    (build_arm "$a") >"out/$a.log" 2>&1 & kids+=("$!")
done
status=0
for pid in "${kids[@]}";do wait "$pid" || status=1;done
exit "$status"
