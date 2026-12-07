#!/usr/bin/env bash
# Run from a disposable checkout. Arguments: baseline commit, candidate commit, panel, output directory.
set -eu
base=$(git rev-parse "$1^{commit}")
candidate=$(git rev-parse "$2^{commit}")
panel=$3
out=$(mkdir -p "$4" && realpath "$4")
repo=$(git rev-parse --show-toplevel)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cp -r "$repo/research/encoded-path-costs" "$tmp/probes"
git worktree add --quiet --detach "$tmp/source" "$base"
trap 'git -C "$repo" worktree remove --force "$tmp/source"; rm -rf "$tmp"' EXIT
read -r server_cpu client_cpu < <(python3 -c 'import os; a=sorted(os.sched_getaffinity(0)); print(a[0],a[-1])')
export CARGO_TARGET_DIR="$tmp/target" CARGO_INCREMENTAL=0
mkdir -p "$tmp/probe/src" "$tmp/disk"
cp "$tmp/probes/typed/probe.rs" "$tmp/probe/src/main.rs"
cat > "$tmp/probe/Cargo.toml" <<TOML
[package]
name="typed-batch-probe"
version="0.1.0"
edition="2024"
[dependencies]
nazo-state={path="$tmp/source"}
[profile.release]
lto="thin"
codegen-units=1
debug=1
[lints.rust]
unexpected_cfgs = { level = "warn", check-cfg = ['cfg(count_alloc)'] }
TOML
for arm in A B; do
    rev=$base
    if [ "$arm" = B ]; then rev=$candidate; fi
    git -C "$tmp/source" checkout --quiet --detach "$rev"
    # A git commit's timestamp is independent of the current build dependencies.
    find "$tmp/source/src" "$tmp/source/crates" -type f -exec touch {} +
    if [ "$panel" = typed ]; then
        cp "$tmp/source/Cargo.lock" "$tmp/probe/Cargo.lock"
        for kind in time alloc; do
            args=()
            if [ "$kind" = alloc ]; then args=(-- --cfg count_alloc); fi
            cargo rustc --release --manifest-path "$tmp/probe/Cargo.toml" "${args[@]}"
            cp "$CARGO_TARGET_DIR/release/typed-batch-probe" "$tmp/$arm-$kind"
        done
    else
        cargo build --release --locked -p nazo-state-server --manifest-path "$tmp/source/Cargo.toml"
        cp "$CARGO_TARGET_DIR/release/nazo-state-server" "$tmp/$arm-server"
    fi
done
rustc -Vv > "$out/toolchain.txt"
git -C "$repo" rev-parse "$base" "$candidate" > "$out/commits.txt"
case "$panel" in
    typed)
        sha256sum "$tmp/"{A,B}-{time,alloc} > "$out/binaries.sha256"
        python3 "$tmp/probes/typed/run.py" "$tmp" "$out/typed.jsonl" "$server_cpu"
        ;;
    conditional)
        sha256sum "$tmp/"{A,B}-server > "$out/binaries.sha256"
        cc -O2 -fPIC -shared "$tmp/probes/conditional/clock.c" -o "$tmp/clock.so" -ldl
        taskset -c "$client_cpu" python3 "$tmp/probes/conditional/run.py" "$tmp/A-server" "$tmp/B-server" "$out/conditional.jsonl" "$tmp/disk" "$tmp/clock.so" --server-cpu "$server_cpu"
        ;;
    *) exit 2 ;;
esac
