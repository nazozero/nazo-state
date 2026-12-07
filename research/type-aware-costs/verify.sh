#!/usr/bin/env bash
# One panel per isolated machine. Arguments: panel and empty output directory.
set -euo pipefail
repo=$(git rev-parse --show-toplevel)
base=708e314b879676d449bd75812e6137da0dd9258a
panel=$1
out=$(mkdir -p "$2" && realpath "$2")
scratch=$(mktemp -d)
trap 'git -C "$repo" worktree remove --force "$scratch/base" 2>/dev/null || true; rm -rf -- "$scratch"' EXIT
git worktree add --quiet --detach "$scratch/base" "$base"
git rev-parse HEAD HEAD:src HEAD:crates > "$out/source.txt"
rustc -Vv >> "$out/source.txt"
df -PT "$scratch" >> "$out/source.txt"
study=research/type-aware-costs
previous=research/state-change-costs
case "$panel" in
    interop)
        joint="$scratch/interop-engine"
        mkdir -p "$joint/examples"
        cp -R "$repo"/{Cargo.toml,Cargo.lock,rust-toolchain.toml,README.md,src,crates} "$joint/"
        cp "$repo/$study/interop.rs" "$joint/examples/interop.rs"
        cargo build --release --locked --manifest-path "$scratch/base/Cargo.toml" -p nazo-state-server --target-dir "$scratch/base-target"
        cargo build --release --locked --manifest-path "$joint/Cargo.toml" -p nazo-state-server --target-dir "$joint/target"
        cargo build --release --locked --manifest-path "$joint/Cargo.toml" -p nazo-state --features fixed-clock --example interop --target-dir "$joint/target"
        PYTHONDONTWRITEBYTECODE=1 python3 "$repo/$study/interop.py" "$repo" "$joint/target/release/examples/interop" \
            "$scratch/base-target/release/nazo-state-server" "$joint/target/release/nazo-state-server" "$out" "$out/interop.json" ;;
    counters) bash "$study/run-counters.sh" "$scratch/base" "$scratch" "$out" ;;
    fields) python3 "$study/field-compare.py" "$scratch/base" "$repo" "$out" ;;
    overlap) python3 "$study/overlap.py" "$repo" "$out" ;;
    large-checkpoint) python3 "$study/large-checkpoint.py" "$scratch/base" "$repo" "$out" ;;
    writer) bash "$previous/checkpoint/reproduce.sh" "$scratch/base" "$repo" "$scratch/writer"
        cp "$scratch/writer/"{summary.csv,processes.csv,clock.log} "$out" ;;
    numeric) CANDIDATE_REF=HEAD bash "$previous/atomic/run.sh" "$base" numeric "$scratch/num"
        cp "$scratch/num/"{*.json,*.jsonl,*.sha256} "$out/" ;;
    peers|sync-peers) flags=()
        if [[ $panel = sync-peers ]]; then flags+=(--sync); fi
        python3 "$previous/peers.py" "$base" HEAD "$scratch/peers" "${flags[@]}"
        cp -r "$scratch/peers/evidence/." "$out/" ;;
    embedded-soak) bash "$previous/embedded-soak.sh" "$repo" "$out" "$scratch" ;;
    memory|write|sync)
        cargo build -p nazo-state-server --release --locked --target-dir "$scratch/build"
        python3 research/encoded-engine/continuation/evidence/adoption/longrun/continuous.py "$repo" "$scratch/build/release/nazo-state-server" "$scratch" "$out" "$panel" --seconds 1800 --period 0.01 ;;
    *) echo "Unknown panel $panel" >&2; exit 2 ;;
esac
