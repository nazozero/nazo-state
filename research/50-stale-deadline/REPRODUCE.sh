#!/bin/sh
# Run from a checkout containing this study. Place the generated outputs outside it.
set -eu
here=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
dest=${1:?provide an empty destination directory}
mkdir -p "$dest"
dest=$(cd "$dest" && pwd)
mkdir "$dest/base" "$dest/candidate" "$dest/results"
for arm in base candidate; do
    git -C "$repo" archive af3f425c13d345e168eddb91dec60ee53baee237 | tar -x -C "$dest/$arm"
    mkdir -p "$dest/$arm/examples"
    cp "$here/probes/layout.rs" "$dest/$arm/examples/ttl_layout.rs"
    cp "$here/probes/open.rs" "$dest/$arm/examples/ttl_open_probe.rs"
    cp "$here/probes/distinct.rs" "$dest/$arm/examples/ttl_distinct.rs"
    cp "$here/panel/main.rs" "$dest/$arm/examples/ttl_panel.rs"
done
(cd "$dest/candidate" && patch -p1 < "$here/candidate.patch")
cargo +1.100.0 test --locked --all-features --manifest-path "$dest/candidate/Cargo.toml"
RUSTC="$(rustup which --toolchain 1.100.0 rustc)" python3 "$here/probes/check_debt.py" "$dest/candidate/src/store.rs"
for arm in base candidate; do
    cargo +1.100.0 build --locked --release --manifest-path "$dest/$arm/Cargo.toml" --example ttl_panel --example ttl_open_probe --example ttl_distinct --example ttl_layout
    "$dest/$arm/target/release/examples/ttl_layout" > "$dest/results/layout-$arm.csv"
done
b=$dest/base/target/release/examples
c=$dest/candidate/target/release/examples
# Pin identical guest CPUs on both arms. Select six allowed guest CPUs on another host.
cpus=${TTL_CPUS:-1-6}
lock=${TTL_TIMING_LOCK:-/tmp/nazo-state-round5-timing.lock}
"$b/ttl_distinct" baseline 1 1500 > "$dest/results/distinct-baseline.csv"
"$c/ttl_distinct" candidate 1 1500 > "$dest/results/distinct-candidate.csv"
flock "$lock" taskset -c "$cpus" python3 "$here/panel/run.py" "$b/ttl_panel" "$c/ttl_panel" "$dest/results/panel.jsonl" --ops 524288 --reps 4
flock "$lock" taskset -c "$cpus" python3 "$here/probes/open_run.py" "$b/ttl_open_probe" "$c/ttl_open_probe" "$dest/results" --reps 4
cp "$here/summarize.py" "$dest/summarize.py"
python3 "$dest/summarize.py"
