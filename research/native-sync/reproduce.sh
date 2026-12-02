#!/usr/bin/env bash
set -euo pipefail

# Copy this file, its sibling scripts, and the named source archive into ROOT.
# ROOT and the CPU affinity list in run.py identify the recorded experiment.
root=/workspace/nazo-current-native-sync
cd "$root"
archive=nazo-native-sync-726dd6b3.tar
git get-tar-commit-id < "$archive" > source-commit.txt
test "$(cat source-commit.txt)" = 726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63
rustc +1.100.0 -Vv > toolchain.txt
cargo +1.100.0 -V >> toolchain.txt
uname -a >> toolchain.txt
taskset -pc $$ >> toolchain.txt
cat /sys/fs/cgroup/cpu/cpu.cfs_quota_us /sys/fs/cgroup/cpu/cpu.cfs_period_us >> toolchain.txt
findmnt -T "$root" >> toolchain.txt

mkdir stock source
tar -xf "$archive" -C stock
tar -xf "$archive" -C source
(
    cd source
    python3 ../make-study.py
    rustfmt +1.100.0 --edition 2024 src/commit.rs src/durable.rs
)
python3 prepare-measure.py
cc -O2 -shared -fPIC -o probe.so probe.c
for tree in stock source; do
    target=build
    if [ "$tree" = stock ]; then
        target=stock-build
    fi
    flock /tmp/nazo-state-round5-timing.lock \
        cargo +1.100.0 build --locked --offline --release \
        --manifest-path "$tree/acceptance/Cargo.toml" --bin acceptance-closed \
        --target-dir "$root/$target"
done
python3 run.py freeze "$root/measure"
python3 run.py run "$root/measure"
python3 report.py "$root/measure" "$root/evidence"

