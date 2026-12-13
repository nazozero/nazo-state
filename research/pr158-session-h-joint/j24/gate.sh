#!/bin/bash
set -euo pipefail
export RUSTUP_TOOLCHAIN=1.100.0 CARGO_NET_OFFLINE=true CARGO_INCREMENTAL=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_PROFILE_DEV_DEBUG=0
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS LD_PRELOAD H_PROFILE_FD H_REGISTER H158_OBS CARGO_TARGET_DIR
cp ../access/{clock_control.rs,lru.rs,many.rs} .
mkdir test-coarse
tar -C coarse --exclude='target*' -cf - .|tar -C test-coarse -xf -
f=test-coarse/src/byte_memory/access
mkdir -p "$f"
(cat clock_control.rs;echo;cat lru.rs;echo;cat many.rs) >"$f/clock_control.rs"
sed -i '/^fn seconds() -> u32 {/a\    #[cfg(test)] if let Some(now)=clock_control::next(){return now;}' "$f.rs"
printf '\n#[cfg(test)]\nmod clock_control;\n' >>"$f.rs"
(cd test-coarse; H_SHAPE=coarse cargo test --locked -j4 -p nazo-state --lib -- byte_memory::access::clock_control:: --nocapture --test-threads=1) >out/guard-coarse.log 2>&1
sha256sum clock_control.rs lru.rs many.rs test-coarse/src/byte_memory/access.rs >out/clocks.id
grep -E 'LRU birth|lru_readers_never_|^test .*::(paused_multi|group_boundaries)|^test result:' out/guard-coarse.log >out/locks.txt
(cd ../sq6-q;cat events.rs;echo;cat ru_extra.rs;echo;sed '/CLOCK_REALTIME =>/a\        libc::CLOCK_MONOTONIC_COARSE => count(13,1),' clock.rs)>ages.rs
rustc --edition 2024 -O --crate-type cdylib ages.rs --extern libc="$(find anchor/target-builtin/release/build/libc -name 'liblibc-*.rlib' -print -quit)"
for p in ru13 emb13;do
    sed -e 's/13Q/14Q/g;s/,104,0/,112,0/g;s/libhru.so/libages.so/g' "$p.py" >"$p-extra.py"
done
ln -s ../libages.so j1/libages.so
sha256sum libages.so ages.rs ru13-extra.py emb13-extra.py >out/counters.id
echo 0 >gated
