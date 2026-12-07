#!/usr/bin/env bash
set -euo pipefail
root=$(pwd)
study="$root/research/encoded-engine"
result="$RUNNER_TEMP/results"
base="$RUNNER_TEMP/main"
prior="$RUNNER_TEMP/prior"
cpu=$(python3 -c 'import os; print(min(os.sched_getaffinity(0)))')
case "$PANEL" in
  embedded)
    # Allow the driver to resolve the three Cargo projects' pinned dependencies.
    cargo fetch --manifest-path "$base/Cargo.toml" --locked
    cargo fetch --locked
    taskset -c "$cpu" python3 "$study/run_embedded.py" "$base" "$root" "$result/embedded.csv" --projection --rounds 6
    ;;
  layout)
    extra="$RUNNER_TEMP/width"
    git worktree add --detach "$extra" "$PRIOR"
    git -C "$extra" apply "$study/empty-refill/wide-key-tail.patch"
    cargo test --manifest-path "$extra/Cargo.toml" --locked -p nazo-state --lib wide_key_tail_keeps_exact_boundaries_and_owners_across_promotion
    python3 "$study/empty-refill/run.py" "$base" "$prior" "$root" "$result/refill.csv" --prototype "$extra" --keys 65536
    ;;
  pair)
    extra="$RUNNER_TEMP/pair"
    git worktree add --detach "$extra" HEAD
    git -C "$extra" apply "$study/field-update/pair-extent.patch"
    cargo test --manifest-path "$extra/Cargo.toml" --locked --all-features -p nazo-state --test typed_access
    cargo fetch --manifest-path "$base/Cargo.toml" --locked
    cargo fetch --locked
    taskset -c "$cpu" python3 "$study/run_embedded.py" "$root" "$extra" "$result/pair.csv" --same-api --modes tx2 --rounds 8
    ;;
  tcp|fields|recovery)
    trees=("$base" "$prior" "$root")
    for tree in "${trees[@]}"; do
      cargo build --manifest-path "$tree/Cargo.toml" -p nazo-state-server --locked --release
    done
    servers=()
    libs=()
    for tree in "${trees[@]}"; do
      servers+=("$tree/target/release/nazo-state-server")
      mapfile -t matches < <(find "$tree/target/release" -name 'libnazo_state-*.rlib')
      [[ ${#matches[@]} == 1 ]]
      libs+=("${matches[0]}")
    done
    case "$PANEL" in
      tcp)
        python3 "$study/tcp/footprint/probe.py" "${servers[@]}" "$result/tcp" --rounds 6
        mkdir -p "$RUNNER_TEMP/cross"
        python3 "$study/tcp/cross_version.py" "${servers[0]}" "${servers[2]}" "$RUNNER_TEMP/cross" "$result/cross-version.json"
        ;;
      fields)
        python3 "$study/field-update/run.py" "${libs[@]}" "$result/fields" "$RUNNER_TEMP/field-wal" --cpu "$cpu" --rounds 6
        ;;
      recovery)
        python3 "$study/continuation/recovery.py" "${libs[@]}" "$result/recovery.csv"
        ;;
    esac
    ;;
  *) exit 2 ;;
esac
