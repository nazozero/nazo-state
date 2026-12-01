#!/usr/bin/env bash
set -euo pipefail
here=$(cd -- "$(dirname -- "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
out=$(realpath -m "$1")
workers=$2
aux=$3
mode=()
if [[ ${4:-full} == single ]]; then mode=(--single); fi
lock=/tmp/nazo-state-round5-timing.lock
baseline=af3f425c13d345e168eddb91dec60ee53baee237
mkdir -p "$out/baseline" "$out/official"
git -C "$repo" archive "$baseline" | tar -xf - -C "$out/baseline"
cd "$out/baseline/acceptance"
mkdir -p bridge75-client
cp "$here/client/iface.rs" bridge75-client/main.rs
cp "$here/client/adapter.rs" "$here/client/wire.rs" bridge75-client/
cp "$here/bridge.rs" .
python3 "$here/flush.py" bridge.rs bridge-flush.rs
cat >> Cargo.toml <<'BINS'

[[bin]]
name = "interfaces"
path = "bridge75-client/main.rs"

[[bin]]
name = "bridge75"
path = "bridge.rs"

[[bin]]
name = "bridge75flush"
path = "bridge-flush.rs"
BINS
flock "$lock" cargo +1.100.0 build --locked --release --bin interfaces --bin bridge75 --bin bridge75flush --target-dir "$out/target"
for engine in redis valkey; do
    case "$engine" in
        redis) owner=redis; commit=215f2e33da9dfb2e0783cdd3a7acd29f8f6e9dd2;;
        valkey) owner=valkey-io; commit=d1a551720f5feb1a2ff5b9a7b5e22520ae77eeef;;
    esac
    tree="$out/official/$engine"
    git init -q "$tree"
    git -C "$tree" fetch -q --no-tags --depth=1 "https://github.com/$owner/$engine.git" "$commit"
    git -C "$tree" checkout -q --detach FETCH_HEAD
    test "$(git -C "$tree" rev-parse HEAD)" = "$commit"
    git -C "$tree" rev-parse HEAD 'HEAD^{tree}' > "$out/$engine.source"
    flock "$lock" make -C "$tree" -j4 BUILD_TLS=no > "$out/$engine.build.log" 2>&1
    git -C "$tree" diff --exit-code --no-ext-diff
done
rustc +1.100.0 -vV > "$out/rustc.txt"
redis="$out/official/redis/src/redis-server"
valkey="$out/official/valkey/src/valkey-server"
client="$out/target/release/interfaces"
bridge="$out/target/release/bridge75"
python3 "$here/panel75.py" --client "$client" --bridge "$bridge" --redis "$redis" --valkey "$valkey" --cores "$workers" --aux "$aux" --output "$out/smoke.jsonl" --smoke
python3 "$here/panel75.py" --client "$client" --bridge "$bridge" --redis "$redis" --valkey "$valkey" --cores "$workers" --aux "$aux" --output "$out/panel.jsonl" "${mode[@]}"
if (( ${#mode[@]} == 0 )); then
    python3 "$here/flush-panel.py" --client "$client" --bridge "$out/target/release/bridge75flush" --cores "$workers" --aux "$aux" --output "$out/flush.jsonl"
fi

