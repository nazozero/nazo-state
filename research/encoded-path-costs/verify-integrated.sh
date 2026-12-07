#!/usr/bin/env bash
# Run from a checkout of the candidate. Arguments: baseline ref, panel, output directory.
set -eu
base=$(git rev-parse "$1^{commit}")
candidate=$(git rev-parse HEAD)
panel=$2
out=$(mkdir -p "$3" && realpath "$3")
repo=$(git rev-parse --show-toplevel)
tmp=$(mktemp -d)
old="$tmp/base"
git worktree add --quiet --detach "$old" "$base"
trap 'git -C "$repo" worktree remove --force "$old"; rm -rf "$tmp"' EXIT
tools="$repo/research/encoded-path-costs"
export CARGO_TARGET_DIR="$tmp/target" CARGO_INCREMENTAL=0
export PYTHONDONTWRITEBYTECODE=1
read -r a b < <(python3 -c 'import os; a=sorted(os.sched_getaffinity(0)); print(a[0],a[-1])')
mkdir "$tmp/disk"
rustc -Vv > "$out/toolchain.txt"
git rev-parse "$base" "$candidate" > "$out/commits.txt"
case "$panel" in
    soak-*)
        cargo build --release --locked -p nazo-state-server
        exe="$CARGO_TARGET_DIR/release/nazo-state-server"
        sha256sum "$exe" > "$out/binaries.sha256"
        python3 research/encoded-engine/continuation/evidence/adoption/longrun/continuous.py "$repo" "$exe" "$tmp/disk" "$out" "${panel#soak-}" --seconds 1800 --period .15
        ;;
    numeric)
        for arm in A B; do
            tree=$old
            if [ "$arm" = B ]; then tree=$repo; fi
            cargo build --release --locked -p nazo-state-server --manifest-path "$tree/Cargo.toml"
            cp "$CARGO_TARGET_DIR/release/nazo-state-server" "$tmp/$arm"
        done
        cp -r "$tools/numeric" "$tmp/numeric"
        archive="$repo/research/encoded-engine/continuation/evidence/0c263b82/counter-cause.tar.xz"
        tar -xOf "$archive" counter-cause/panel.py > "$tmp/numeric/tcp.py"
        sh "$tmp/numeric/run-wire.sh" "$repo" "$tmp/A" "$tmp/B" "$out" "$tmp/disk" "$a" "$b"
        ;;
    checkpoint)
        for factor in stream guard early; do
            dir="$tmp/$factor"
            git clone --quiet --shared --no-checkout "$repo" "$dir"
            git -C "$dir" checkout --quiet --detach "$base"
            patch=checkpoint
            if [ "$factor" = guard ]; then patch=guard; fi
            git -C "$dir" apply "$tools/checkpoint/$patch.patch"
            if [ "$factor" = early ]; then git -C "$dir" apply "$tools/checkpoint/guard.patch"; fi
        done
        CHECKPOINT_BENCH_TARGET_DIR="$tmp/target" python3 "$tools/checkpoint/study.py" "$out" "$old" stream="$tmp/stream" guard="$tmp/guard" early="$tmp/early" integrated="$repo"
        ;;
    *) exit 2 ;;
esac
