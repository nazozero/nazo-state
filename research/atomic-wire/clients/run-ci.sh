#!/usr/bin/env bash
# Local equivalents of the CI gates, using the prepared offline cargo cache.
set -euo pipefail
area=$(cd "$(dirname "$0")" && pwd)
tree="$area/candidate-source"
target="$area/ci-target"
scratch="$area/ci-scratch"
mkdir -p "$target" "$scratch" "$area/ci-logs"
out="$area/ci-summary.tsv"
test ! -e "$out"
run() {
    local name=$1
    shift
    local status
    if (cd "$tree" && flock /tmp/nazo-state-round5-timing.lock "$@") >"$area/ci-logs/$name.log" 2>&1
    then
        status=0
    else
        status=$?
    fi
    printf '%s\t%s\t%s\n' "$name" "$status" "$(sha256sum "$area/ci-logs/$name.log" | cut -d' ' -f1)" >> "$out"
    printf '%s status=%s\n' "$name" "$status"
}
# Git is used only to enumerate the immutable archive's input files.
test -d "$tree/.git" || git -C "$tree" init --quiet
run source-manifest python3 tools/source_manifest.py check
run fmt cargo +1.100.0 fmt --all -- --check
run clippy cargo +1.100.0 clippy --target-dir "$target" --workspace --all-targets --all-features --locked --offline -- -D warnings
run no-default cargo +1.100.0 test --target-dir "$target" -p nazo-state --no-default-features --locked --offline
run persistence cargo +1.100.0 test --target-dir "$target" -p nazo-state --features persistence --locked --offline
run all-debug cargo +1.100.0 test --target-dir "$target" --workspace --all-features --locked --offline
run all-release cargo +1.100.0 test --target-dir "$target" --workspace --all-features --release --locked --offline
run release-build cargo +1.100.0 build --target-dir "$target" --release --workspace --locked --offline
run admission python3 crates/nazo-state-server/tests/linux/admission.py "$tree/target/release/nazo-state-server"
run directory-sync python3 tools/acceptance/check_directory_sync.py --output "$area/ci-directory-sync.json"
run owned-faults bash -e -o pipefail -c '
    target=$1; area=$2; scratch=$3
    test_bin=$(cargo +1.100.0 test --target-dir "$target" --locked --offline --features persistence --test owned_many_durable --no-run --message-format=json | python3 -c '"'"'import json,sys; print(next(obj["executable"] for line in sys.stdin if (obj := json.loads(line)).get("executable") and obj["target"]["name"] == "owned_many_durable"))'"'"')
    python3 tools/acceptance/check_owned_many_faults.py --test-binary "$test_bin" --data-root "$scratch" --output "$area/ci-bounded-write-faults.json"
' _ "$target" "$area" "$scratch"
run acceptance-fmt cargo +1.100.0 fmt --manifest-path acceptance/Cargo.toml -- --check
run acceptance-test cargo +1.100.0 test --target-dir "$area/ci-acceptance-target" --manifest-path acceptance/Cargo.toml --locked --offline
run acceptance-clippy cargo +1.100.0 clippy --target-dir "$area/ci-acceptance-target" --manifest-path acceptance/Cargo.toml --all-targets --all-features --locked --offline -- -D warnings
run acceptance-python python3 -m unittest discover -s acceptance -p 'test_*.py'
awk -F '\t' '$2!=0 {n++} END {exit n?1:0}' "$out"

