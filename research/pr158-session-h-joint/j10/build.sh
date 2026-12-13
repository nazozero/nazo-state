#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS CARGO_TARGET_DIR
build(){
    local a="$1" product=tcp/bin/"$1"
    python3 -B identity.py "$a"|cmp - out/"$a".tree
    echo "$a started $(date -u)"
    (cd "$a"
     CARGO_TARGET_DIR="$PWD/target-builtin" cargo build -j5 --release --locked -p nazo-state-server)
    ln -s "../../$a/target-builtin/release/nazo-state-server" "$product"
    { sha256sum "$product" "$a/Cargo.lock";readelf -n "$product"|grep 'Build ID' || echo 'no build id'; } >out/"$a".id
    if [[ "$a" != base ]];then
        bash sessions_link.sh "$a" builtin commands >>out/"$a".id
    fi
    echo "built $a $(date -u)"
}
test "$(cat get.rc)" = 0
rustc --edition 2024 -O sq6-r1/client.rs -o tcp/client
kids=()
for a in "$@";do
    (build "$a") >out/release-"$a".log 2>&1 & kids+=("$!")
done
status=0
for pid in "${kids[@]}";do wait "$pid" || status=1;done
exit "$status"
