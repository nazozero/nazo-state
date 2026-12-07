#!/usr/bin/env bash
# Run one panel on a dedicated Linux host, from the candidate checkout.
set -euo pipefail
panel=$1
out=$(mkdir -p "$2" && realpath "$2")
repo=$(git rev-parse --show-toplevel)
base=73510f489343fdeea676553da01ef499e09e3566
old=research/state-change-costs
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
git rev-parse HEAD HEAD:src HEAD:crates > "$out/revision.txt"
rustc -Vv >> "$out/revision.txt"
df -PT "$scratch" > "$out/device.txt"
case "$panel" in
    peers|sync-peers)
        flags=()
        if [[ $panel = sync-peers ]]; then flags+=(--sync); fi
        python3 "$old/peers.py" "$base" HEAD "$scratch/work" "${flags[@]}"
        cp -r "$scratch/work/evidence/." "$out/" ;;
    embedded)
        git worktree add --quiet --detach "$scratch/base" "$base"
        # Preserve the historical driver and set its pinned baseline to this round's A.
        sed "s/^BASE = .*/BASE = \"$base\"/" "$old/embedded.py" > "$scratch/embedded.py"
        python3 "$scratch/embedded.py" "$scratch/base" "$repo" "$out" "$scratch/wal"
        git worktree remove "$scratch/base" ;;
    arrival)
        bash "$old/fixed-arrival.sh" "$base" HEAD "$scratch/arrival"
        cp -r "$scratch/arrival/report/." "$out/" ;;
    writer)
        mkdir "$scratch/base"
        git archive "$base" | tar -x -C "$scratch/base"
        bash "$old/checkpoint/reproduce.sh" "$scratch/base" "$repo" "$scratch/cp"
        cp "$scratch/cp/"{summary.csv,processes.csv,clock.log} "$out/" ;;
    embedded-soak) bash "$old/embedded-soak.sh" "$repo" "$out" "$scratch" ;;
    memory|write|sync)
        cargo build --release --locked -p nazo-state-server --target-dir "$scratch/build"
        python3 research/encoded-engine/continuation/evidence/adoption/longrun/continuous.py "$repo" "$scratch/build/release/nazo-state-server" "$scratch" "$out" "$panel" --seconds 1800 --period 0.02 ;;
    *) exit 2 ;;
esac
