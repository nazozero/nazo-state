#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H158_OBS CARGO_TARGET_DIR
check(){
    local a=$1
    cd "$a"
    cargo fmt --all -- --check
    cargo test --locked -j4 -p nazo-state-server --lib --test embedded_commands --test diagnostics_families --test client_tracking --test client_replies --test command_routes --test session_routes --test lua_trace_hooks --test lua_runtime -- --test-threads=2
    cargo test --locked -j4 -p nazo-state-server --test tcp -- monitor diagnostic slowlog commandstats pipeline --test-threads=1
    cargo test --locked -j4 -p nazo-state-server --lib --test diagnostics_families --no-default-features -- diagnostics:: client:: commands::metadata stats_only --test-threads=1
    cargo clippy --workspace --all-targets --all-features --locked -j4 -- -D warnings
}
on_copy(){
    local a="$1" d="extra-$1"
    mkdir "$d"
    tar -C "$a" --exclude='target*' -cf - .|tar -C "$d" -xf -
    if [[ "$a" == catalog ]];then
        cat sq6-m/verify-words.rs >>"$d"/crates/nazo-state-server/src/client.rs
    else
        cp turn.rs "$d"/crates/nazo-state-server/src/diagnostics/binding_tests.rs
        printf '\n#[cfg(test)]\nmod binding_tests;\n' >>"$d"/crates/nazo-state-server/src/diagnostics.rs
    fi
    cd "$d"
    for feat in full minimal;do
        extra=()
        if [ "$feat" = minimal ];then extra+=(--no-default-features);fi
        cargo test --locked -j3 -p nazo-state-server --lib "${extra[@]}" -- diagnostics::binding_tests catalog_and_client_id_agree --test-threads=1 --nocapture
    done
}
kids=()
for a in read joined catalog;do
   (check "$a") >"out/gates-$a.log" 2>&1 &kids+=("$!")
done
for a in carry local catalog;do
   (on_copy "$a") >"out/extra-$a.log" 2>&1 &kids+=("$!")
done
status=0
for pid in "${kids[@]}";do wait "$pid" || status=1;done
exit "$status"
