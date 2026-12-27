#!/usr/bin/env bash
set -euo pipefail
targets=(x86_64-unknown-linux-gnu i686-unknown-linux-musl armv7-unknown-linux-musleabihf)
root=$(mktemp -d)
trap 'rm -rf "$root"' EXIT
phase() {
    NAZO_CROSS_PHASE="$1" cargo test -q --locked -p nazo-state --no-default-features --features persistence \
        --target "$2" --test cross_recovery
}
for writer in "${targets[@]}"; do
    for reader in "${targets[@]}"; do
        [[ "$writer" != "$reader" ]] || continue
        echo "$writer WAL -> $reader checkpoint and tail -> $writer"
        export NAZO_CROSS_DIR="$root/$writer-$reader"
        phase write "$writer"
        phase checkpoint "$reader"
        phase read "$writer"
    done
done
