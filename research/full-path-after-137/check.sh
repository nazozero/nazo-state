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
    hot-sync|interop)
        for arm in A B; do
            ref=$base
            if [[ $arm = B ]]; then ref=HEAD; fi
            tree="$scratch/$arm"
            mkdir -p "$tree"
            git archive "$ref" Cargo.toml Cargo.lock src crates README.md | tar -x -C "$tree"
            cargo build --manifest-path "$tree/Cargo.toml" --release --locked -p nazo-state-server
            git ls-tree "$ref" src crates >> "$out/arm-trees.txt"
        done
        if [[ $panel = interop ]]; then
            tree="$scratch/B"
            mkdir -p "$tree/examples"
            cp research/type-aware-costs/interop.rs "$tree/examples/interop.rs"
            cargo build --manifest-path "$tree/Cargo.toml" --release --locked --features fixed-clock --example interop
            python3 research/type-aware-costs/interop.py "$repo" "$tree/target/release/examples/interop" "$scratch/A/target/release/nazo-state-server" "$tree/target/release/nazo-state-server" "$scratch" "$out/interop.json"
        else
            driver="$scratch/probe"
            mkdir -p "$driver"
            tar -xzf research/type-aware-costs/receipts/embedded-hot-sync.tar.gz -C "$driver" build.py panel.py summary.py crash.py
            # The old local mask used CPUs 4-7. Use this host's actual affinity.
            mask=$(python3 -c 'import os; print(",".join(map(str,sorted(os.sched_getaffinity(0))[:4])))')
            sed -i "s/'4-7'/'$mask'/g" "$driver/panel.py" "$driver/crash.py"
            echo "$mask" > "$out/cpu-mask.txt"
            python3 "$driver/build.py" "$repo" "$scratch/A/target/release" "$scratch/B/target/release" "$driver/bin"
            python3 "$driver/panel.py" "$driver/bin" "$scratch" "$driver/rounds.csv"
            python3 "$driver/summary.py"
            python3 "$driver/crash.py" "$repo" "$scratch/A/target/release" "$scratch/B/target/release" "$scratch"
            sha256sum "$driver/bin/"* > "$out/binaries.sha256"
            cp "$driver/"{rounds.csv,summary.csv,cross-kill.csv} "$out/"
        fi ;;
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
