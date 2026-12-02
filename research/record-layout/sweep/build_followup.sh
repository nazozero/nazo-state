#!/bin/sh
set -eu
cd /work/sweep84
python3 prepare_followup.py
build_arm() {
    arm=$1
    for kind in plain allocator; do
        flags='--check-cfg=cfg(sweep_alloc)'
        if test "$kind" = allocator; then
            flags="$flags --cfg=sweep_alloc"
        fi
        CARGO_TARGET_DIR="/work/sweep84/target-$arm-$kind" RUSTFLAGS="$flags" taskset -c 4-8 \
            cargo +1.100.0 build --offline --locked --release -j 2 --bin sweep-followup \
            --manifest-path "$arm/acceptance/Cargo.toml" > "followup-$arm-$kind-build.log" 2>&1
    done
}
(build_arm baseline) &
a=$!
(build_arm tuple) &
b=$!
wait "$a"
wait "$b"
sha256sum target-*/release/sweep-followup > followup-elf.txt
taskset -c 9 python3 run_followup.py > followup.progress
