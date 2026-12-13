#!/bin/bash
# Run in visit after timing. No generated test code in any measured tree.
set -euo pipefail
test "$(cat timed)" = 0
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR LD_PRELOAD H_PROFILE_FD H158_OBS
sed -i 's/\r$//' clock_control.rs lru.rs many.rs boundary.rs
for a in joint view batch;do
    f="border-$a/src/byte_memory/access"
    mkdir "border-$a"
    tar -C "$a" --exclude='target*' -cf - .|tar -C "border-$a" -xf -
    mkdir -p "$f"
    (cat clock_control.rs;echo;cat lru.rs;echo;cat many.rs;echo;cat boundary.rs) >"$f/clock_control.rs"
    sed -i '/^fn seconds() -> u32 {/a\    #[cfg(test)] if let Some(now)=clock_control::next(){return now;}' "$f.rs"
    printf '\n#[cfg(test)]\nmod clock_control;\n' >>"$f.rs"
    (cd "border-$a";H_SHAPE="$a" cargo test --locked -j2 -p nazo-state --lib -- byte_memory::access::clock_control:: --nocapture --test-threads=1) >"out/border-$a.log" 2>&1
    grep 'test result:' "out/border-$a.log"
done
grep -ho 'case arm=.*' out/border-*.log >out/border.txt
test "$(wc -l <out/border.txt)" = 12
sha256sum clock_control.rs lru.rs many.rs boundary.rs border-*/src/byte_memory/access{.rs,/clock_control.rs} >out/border.id
date -u
