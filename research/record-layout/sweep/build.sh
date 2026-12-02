#!/bin/sh
set -eu
cd /work/sweep84
for arm in baseline tuple; do
    mkdir "$arm"
    tar -xf /work/atomic82/candidate.tar -C "$arm"
    cp sweep_probe.rs "$arm/acceptance/"
    cat >> "$arm/acceptance/Cargo.toml" <<'TOML'

[[bin]]
name = "sweep-probe"
path = "sweep_probe.rs"
TOML
    if test "$arm" = tuple; then
        (cd "$arm" && python3 ../patch.py)
    fi
    cp drop_order.rs "$arm/src/store/"
    printf '\n#[cfg(test)]\nmod drop_order;\n' >> "$arm/src/store.rs"
done
build_arm() {
    arm=$1
    cd /work/sweep84
    for kind in plain allocator; do
        flags='--check-cfg=cfg(sweep_alloc)'
        if test "$kind" = allocator; then
            flags="$flags --cfg=sweep_alloc"
        fi
        case_root="/work/sweep84/$arm"
        CARGO_TARGET_DIR="/work/sweep84/target-$arm-$kind" RUSTFLAGS="$flags" taskset -c 4-8 \
            cargo +1.100.0 build --offline --locked --release -j 2 --bin sweep-probe \
            --manifest-path "$case_root/acceptance/Cargo.toml" > "$arm-$kind-build.log" 2>&1
    done
    (
        cd "$arm"
        CARGO_TARGET_DIR="/work/sweep84/target-$arm-test" taskset -c 4-8 cargo +1.100.0 test --offline --locked \
            --release -j 2 --lib store::drop_order::reclaim_in_bucket_order_after_unlock_even_if_drop_unwinds \
            > "../$arm-test.log" 2>&1
    )
}
(build_arm baseline) &
a=$!
(build_arm tuple) &
b=$!
wait "$a"
wait "$b"
sha256sum target-*/release/sweep-probe > elf.txt
