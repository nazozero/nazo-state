#!/usr/bin/env bash
set -euo pipefail
panel=$1
candidate=${2:-dbfa80008352e31cea75b6faea7345abd93a4205}
mkdir -p "$panel/receipt"
repo=$(pwd)
for arm in main candidate; do
    rev=73510f489343fdeea676553da01ef499e09e3566
    if [[ $arm == candidate ]]; then rev=$candidate; fi
    mkdir -p "$panel/$arm"
    git archive "$rev" Cargo.toml Cargo.lock rust-toolchain.toml src crates README.md | tar -xC "$panel/$arm"
    cargo build --release --locked -p nazo-state-server --manifest-path "$panel/$arm/Cargo.toml"
    git rev-parse "$rev" "$rev:src" "$rev:crates" > "$panel/receipt/$arm.txt"
done
drivers=research/command-panel-267/driver
rustc --edition=2024 -O "$drivers/meter.rs" -o "$panel/meter"
sed '/^fn run()/,$d' "$drivers/meter.rs" > "$panel/hot_common.rs"
cp "$drivers/hot.rs" "$panel/hot.rs"
rustc --edition=2024 -O "$panel/hot.rs" -o "$panel/hot"
cd "$panel"
for peer in redis valkey; do
    if [[ $peer == redis ]]; then
        slug=redis/redis
        sha=215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2
    else
        slug=valkey-io/valkey
        sha=d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef
    fi
    mkdir "$peer"
    curl -fsSL --retry 3 "https://codeload.github.com/$slug/tar.gz/$sha" -o "$peer.tgz"
    tar -xf "$peer.tgz" -C "$peer" --strip-components=1
    make -s -C "$peer" -j3 BUILD_TLS=no MALLOC=jemalloc "$peer-server" > "$peer.log" 2>&1
    "$peer/src/$peer-server" --version >> receipt/versions.txt
    echo "$slug $sha" >> receipt/versions.txt
done
rustc -Vv >> receipt/versions.txt
sha256sum meter hot redis.tgz valkey.tgz >> receipt/versions.txt
python3 "$repo/research/full-path-44325/host_panel.py" --drivers "$panel" --rounds 6 --output "$panel/receipt/windows.jsonl" \
    main="$panel/main/target/release/nazo-state-server" candidate="$panel/candidate/target/release/nazo-state-server" \
    redis="$panel/redis/src/redis-server" valkey="$panel/valkey/src/valkey-server"
