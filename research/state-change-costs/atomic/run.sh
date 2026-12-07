#!/usr/bin/env bash
set -euo pipefail
repo=$(git rev-parse --show-toplevel)
scripts=$(cd "$(dirname "$0")" && pwd)
base=$(git -C "$repo" rev-parse "${1}^{commit}")
factor=$2
out=$(mkdir -p "$3" && realpath "$3")
export CARGO_INCREMENTAL=0
for arm in A B; do
    dir="$out/$arm"
    mkdir -p "$dir/tree"
    rev=$base
    if [[ "$arm" == B && -n "${CANDIDATE_REF:-}" ]]; then rev=$CANDIDATE_REF; fi
    git -C "$repo" archive "$rev" Cargo.toml Cargo.lock src crates | tar -x -C "$dir/tree"
    if [[ "$arm" = B && -z "${CANDIDATE_REF:-}" ]]; then (cd "$dir/tree" && patch -p1 < "$scripts/$factor.patch"); fi
    if [ "$factor" = numeric ]; then
        cargo build --locked --release -p nazo-state-server --manifest-path "$dir/tree/Cargo.toml" --target-dir "$dir/target"
        cp "$dir/target/release/nazo-state-server" "$dir/server"
    elif [[ "$factor" = typed || "$factor" = typed-small ]]; then
        mkdir -p "$dir/tree/examples"
        cp "$scripts/typed.rs" "$dir/tree/examples/typed_atomic.rs"
        for kind in time alloc; do
            flags=()
            if [ "$kind" = alloc ]; then flags=(-- --cfg count_alloc); fi
            cargo rustc --locked --release --features persistence --manifest-path "$dir/tree/Cargo.toml" --target-dir "$dir/target" --example typed_atomic "${flags[@]}"
            cp "$dir/target/release/examples/typed_atomic" "$dir/$kind"
        done
    else echo "Unknown factor $factor" >&2; exit 2; fi
done
cd "$repo"
if [ "$factor" = numeric ]; then
    tar -xOf research/encoded-engine/continuation/evidence/0c263b82/counter-cause.tar.xz counter-cause/panel.py > "$out/tcp.py"
    sha256sum "$out"/{A,B}/server > "$out/binaries.sha256"
    for check in check-digits contract fault; do
        python3 research/encoded-path-costs/numeric/"$check".py "$repo" "$out/B/server" "$out/$check.json"
    done
    python3 "$scripts/numeric.py" "$out"
else
    sha256sum "$out"/{A,B}/{time,alloc} > "$out/binaries.sha256"
    if cmp -s "$out/A/time" "$out/B/time"; then echo "identical arms" >&2; exit 1; fi
    python3 "$scripts/typed.py" "$out"
fi
