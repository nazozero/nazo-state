#!/usr/bin/env bash
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
export CARGO_TARGET_DIR="$work/target"
cargo test --manifest-path "$here/Cargo.toml" --locked --all-targets
cargo build --manifest-path "$here/Cargo.toml" --locked --release --examples
bin="$CARGO_TARGET_DIR/release/examples"
timeout 120 "$bin/causal_witness" "$work/concurrent"
"$bin/local_cut_control" "$work/spliced"
cc -Wall -Wextra -Werror -shared -fPIC "$here/fault/rename_stop.c" -ldl -o "$work/rename_stop.so"
driver="$bin/checkpoint_fault_driver"
python3 "$here/fault/check.py" "$driver" "$work/rename_stop.so"
python3 "$here/fault/check_rotation.py" "$driver" "$work/rename_stop.so"
python3 "$here/fault/check_edges.py" --fixed "$driver" "$work/rename_stop.so"
python3 "$here/fault/check_swap.py" --fixed "$driver"
(
    cd "$here/f4/bench"
    sha256sum --check --status SHA256SUMS
    python3 replay.py "$work/f4-tables"
)

