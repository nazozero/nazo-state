#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS LD_PRELOAD H158_OBS H_PROFILE_FD CARGO_TARGET_DIR CARGO_ENCODED_RUSTFLAGS
sed -i 's/\r$//' clock_control.rs lru.rs
control(){
    local a=$1
    mkdir test-"$a"
    tar -C "$a" --exclude='target*' -cf - . | tar -C test-"$a" -xf -
    local f="test-$a/src/byte_memory/access"
    mkdir -p "$f"
    (cat clock_control.rs;echo;cat lru.rs;echo;cat many.rs) >"$f/clock_control.rs"
    sed -i '/^fn seconds() -> u32 {/a\    #[cfg(test)] if let Some(now)=clock_control::next(){return now;}' "$f.rs"
    printf '\n#[cfg(test)]\nmod clock_control;\n' >>"$f.rs"
    (cd test-"$a"; H_SHAPE="$a" cargo test --locked -j4 -p nazo-state --lib -- byte_memory::access::clock_control:: --nocapture --test-threads=1)
}
pids=()
for a in joint view batch;do (control "$a") >"out/guard-$a.log" 2>&1 &pids+=("$!");done
status=0
for pid in "${pids[@]}";do wait "$pid" || status=1;done
sha256sum clock_control.rs lru.rs many.rs test-*/src/byte_memory/access.rs >out/clocks.id
for a in joint view batch;do
   grep -E 'LRU birth|lru_readers_never_|^test .*::(paused_multi|group_boundaries)|^test result:' "out/guard-$a.log"
done >out/locks.txt
echo "$status" >gated
exit "$status"
