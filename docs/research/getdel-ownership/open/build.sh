#!/usr/bin/env bash
# Build the #73 open control from af3f425 using a fresh work directory.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
baseline=af3f425c13d345e168eddb91dec60ee53baee237
test "$#" = 1
mkdir "$1"
out=$(cd "$1" && pwd)
test "$(rustc --version | cut -d' ' -f2)" = "1.100.0"
git clone -q --no-checkout "$repo" "$out/src"
git -C "$out/src" checkout -q --detach "$baseline"
mkdir "$out/causal"
cp "$here/gen-open.py" "$out/causal/"
(cd "$out/causal" && echo '7224e41dc73cf7a98163895f4dc25ada752ffa258c206f2e39610e582755d950  gen-open.py' | sha256sum -c -)
python3 "$out/causal/gen-open.py"
(cd "$out/src/acceptance/causal_open" && echo '4c4957a4da710d802f026803c67ba278bd7b98ee8aa98b96bfeba3661bf12a28  main.rs' | sha256sum -c -)
flock /tmp/nazo-state-round5-timing.lock cargo build --locked --offline --release -j 3 \
    --manifest-path "$out/src/acceptance/Cargo.toml" --target-dir "$out/target" --bin causal-open
sha256sum "$out/target/release/causal-open"
