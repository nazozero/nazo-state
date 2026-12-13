#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0 CARGO_NET_OFFLINE=true
unset LD_PRELOAD H158_OBS RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR
mkdir -p out
gates(){
    local a=$1
    (
    cd "$a"
    cargo fmt --all -- --check
    cargo test --locked -j5 -p nazo-state-server --lib --test embedded_commands --test diagnostics_families --test client_tracking --test client_replies --test command_routes --test session_routes --test lua_trace_hooks --test lua_runtime -- --test-threads=2
    cargo test --locked -j5 -p nazo-state-server --test tcp -- monitor diagnostic slowlog commandstats pipeline --test-threads=1
    cargo test --locked -j5 -p nazo-state-server --lib --no-default-features -- diagnostics:: client:: commands::metadata --test-threads=1
    cargo clippy --workspace --all-targets --all-features --locked -j5 -- -D warnings
    )
}
words(){
    local a="$1" d="check-$1"
    mkdir "$d"
    tar -C "$a" -cf - --exclude='target*' . |tar xf - -C "$d"
    if [[ "$a" = catalog ]];then cat verify-words.rs >>"$d"/crates/nazo-state-server/src/client.rs;fi
    python3 -B check-entry.py "$d"
    (cd "$d"
     cargo test --locked -j4 -p nazo-state-server --lib -- count_observation_entries catalog_and_client_id_agree --nocapture --test-threads=1
     if [[ "$a" = catalog ]];then
         cargo test --locked -j4 -p nazo-state-server --lib --no-default-features -- catalog_and_client_id_agree --nocapture --test-threads=1
     fi)
}
cp ../sq6-a/check-entry.py .
sed '/("get",\&\[b"GET",b"k"\]),/a\            ("repeat",\&[b"gEt",b"k"]),\n            ("repeat",\&[b"GET",b"k"]),' ../sq6-a/check-entry.rs >check-entry.rs
test "$(grep -c '("repeat"' check-entry.rs)" = 2
kids=()
for a in read catalog combine;do
    (gates "$a") >"out/gates-$a.log" 2>&1 & kids+=("$!")
done
for a in anchor catalog; do
    (words "$a") >"out/entry-$a.log" 2>&1 & kids+=("$!")
done
status=0
for pid in "${kids[@]}";do wait "$pid" || status=1;done
test "$status" = 0
for a in anchor catalog;do
    sed -n 's/^.*OBS-H /OBS-H /p' "out/entry-$a.log" >"out/$a.hits"
    test "$(wc -l <"out/$a.hits")" = 24
done
# Validate all reply bytes independently of construction of statistics.
diff -u <(sed -E 's/ \[[^]]+\] / /' out/anchor.hits) <(sed -E 's/ \[[^]]+\] / /' out/catalog.hits)
grep -q 'last-verb-check' out/entry-catalog.log
