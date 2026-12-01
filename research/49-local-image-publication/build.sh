#!/bin/sh
set -eu
# REPO contains af3f425; PREVIOUS is research/49-resident-checkpoint at d7391484.
repo=$(cd "$1" && pwd)
previous=$(cd "$2" && pwd)
out=$(mkdir -p "$3" && cd "$3" && pwd)
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
rustc --version | grep -E '^rustc 1\.100\.0 ' >/dev/null
mkdir -p "$out/bin"
for arm in production encoder local; do
    mkdir "$out/$arm"
    git -C "$repo" archive af3f425c13d345e168eddb91dec60ee53baee237 -- Cargo.toml Cargo.lock README.md src tests tools | tar -x -C "$out/$arm"
    case "$arm" in
        encoder) (cd "$out/$arm" && git apply "$previous/checkpoint.patch");;
        local) (cd "$out/$arm" && git apply "$here/local-checkpoint.patch" && git apply "$here/measured-format.patch");;
    esac
    mkdir "$out/$arm/examples"
    cp "$here/perf/workload.rs" "$out/$arm/examples/workload.rs"
    cp "$here/physical/cut.rs" "$out/$arm/examples/cut.rs"
    CARGO_TARGET_DIR="$out/$arm/target" cargo build --manifest-path "$out/$arm/Cargo.toml" --locked --offline --release --features persistence --examples
    cp "$out/$arm/target/release/examples/workload" "$out/bin/$arm"
    if test "$arm" = local; then cp "$out/$arm/target/release/examples/cut" "$out/bin/cut"; fi
done
