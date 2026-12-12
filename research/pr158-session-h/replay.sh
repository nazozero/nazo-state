#!/bin/bash
# Linux x86_64, Rust 1.100.0. Run inside an empty directory as bash /path/to/replay.sh.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
mkdir bin
cp "$here"/*.rs "$here"/*.py "$here"/native.sh .
python3 - "$here" <<'PY'
import json,sys,pathlib
for name,text in json.loads((pathlib.Path(sys.argv[1])/'controls.json').read_text()).items():
    pathlib.Path(name+'.diff').write_text(text)
PY
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_TARGET_DIR CARGO_PROFILE_RELEASE_LTO CARGO_PROFILE_RELEASE_CODEGEN_UNITS
export RUSTUP_TOOLCHAIN=1.100.0
git -C "$repo" diff 320c490e 5b9f46e -- crates >tracking.diff
git -C "$repo" diff 5b9f46e 79a98d4 -- crates >h.diff
git -C "$repo" diff 79a98d4 338969e -- src/byte_memory/table.rs >lazy.diff
build() {
  local a=$1 ref=$2
  shift 2
  git clone -q --local --no-checkout "$repo" "$a"
  (cd "$a"; git -c advice.detachedHead=false checkout -q "$ref"
   for change in "$@"; do git apply --index "../$change.diff";done
   git write-tree
   cargo build --locked --release -p nazo-state-server
   cp target/release/nazo-state-server ../bin/"$a")
}
build main 6b95449d
build latest 320c490e
build honly 320c490e h
build joined 79a98d4
build slim 79a98d4 scope
build stack 338969e
build pr a0979111
rustc -O --edition=2024 client.rs -o client
bash native.sh main pr stack
python3 wirecheck.py latest honly joined slim stack
python3 paired.py main,latest,honly,joined,slim,stack final >confirm.jsonl
PIN=1 python3 native.py main,pr,stack 6 >native-confirm.jsonl
python3 active.py >active.jsonl
rustc --edition 2024 -O --crate-type cdylib events.rs --extern libc="$(find latest/target/release -name 'liblibc-*.rlib' -print -quit)"
python3 clocks.py --events >events.jsonl
ln bin/latest bin/same
python3 paired.py latest,same leaves >latest-aa.jsonl
python3 isolate.py >isolate.jsonl
python3 pages.py >pages.jsonl
python3 logcheck.py >logcheck.jsonl
python3 logcost.py >logcost.jsonl
python3 summary.py confirm.jsonl native-confirm.jsonl
python3 compare.py confirm.jsonl latest joined qps cpu p99 pss
if [ "${H_DIAG:-0}" = 1 ]; then
  build logleaf 79a98d4 logleaf
  build owner 79a98d4 owner
  build fresh bbf4bf8b
  python3 wirecheck.py logleaf owner fresh
  python3 slowtest.py
  python3 paired.py joined,owner final >owner.jsonl
  python3 paired.py main,fresh leaves >fresh.jsonl
  python3 clocks.py --events --slow >slow-events.jsonl
  rustc --edition 2024 -O --crate-type cdylib clock.rs --extern libc="$(find pr/target/release -name 'liblibc-*.rlib' -print -quit)"
  python3 clocks.py --slow >slow-clocks.jsonl
  for arm in joined owner; do
    git clone -q --local --no-checkout "$repo" "nested-$arm"
    (cd "nested-$arm"
     git -c advice.detachedHead=false checkout -q 79a98d4
     if [ "$arm" = owner ]; then git apply --index ../owner.diff;fi
     cat "$here/nested.rs" >>crates/nazo-state-server/src/diagnostics.rs
     CARGO_PROFILE_TEST_DEBUG=0 cargo test --locked -p nazo-state-server --lib nested_observation_restores_visibility_on_cancel_and_unwind)
  done
fi
if [ "${H_CONTROLS:-0}" = 1 ]; then
  build track a0979111 tracking
  build note a0979111 tracking note
  build diag a0979111 tracking diag
  build combo a0979111 tracking note diag
  build chain a0979111 tracking note diag reuse
  for a in raw lazy; do
    git clone -q --local --no-checkout "$repo" "$a"
    (cd "$a"; git -c advice.detachedHead=false checkout -q a0979111
     if [ "$a" = lazy ];then git apply ../lazy.diff;fi
     cargo build --locked --release -p nazo-state --no-default-features --features fixed-clock,json,key-watch,probabilistic,replication,search,timeseries,vector)
  done
  bash native.sh raw lazy chain
  bash "$here/view.sh"
  ln bin/pr bin/twin
  ln bin/native-pr bin/native-twin
  for a in sample clock;do
    rustc --edition 2024 -O --crate-type cdylib "$a.rs" --extern libc="$(find pr/target/release -name 'liblibc-*.rlib' -print -quit)"
  done
  python3 run.py normal main,pr 2 01234567 2 >base.jsonl
  python3 native.py raw,lazy 6 >lookup.jsonl
  python3 paired.py pr,track,note,diag,combo,chain leaves >leaves.jsonl
  python3 paired.py pr,twin aa >aa.jsonl
  python3 native.py main,pr,chain 6 >core.jsonl
  python3 native.py pr,twin 6 >native-aa.jsonl
  python3 paired.py main,pr,combo final >final.jsonl
  python3 paired.py main,pr,combo width >width.jsonl
  python3 clocks.py >clocks.jsonl
  python3 run.py profile pr,main 1 012 5 >diagnostic.jsonl
  python3 run.py profile combo 1 012 4 >prof-combo.jsonl
  python3 symbols.py *.pc >symbols.txt
  PIN=1 python3 native.py pr,lazy,chain 6 >pinned.jsonl
fi

if [ "${H_TESTS:-0}" = 1 ]; then
  export CARGO_PROFILE_TEST_DEBUG=0
  (cd stack
   cargo fmt --all -- --check
   cargo test --locked -p nazo-state-server --lib --test diagnostics_families --test client_tracking --test client_replies --test embedded_commands --test command_routes
   cargo test --locked -p nazo-state --all-features --lib byte_memory::
   cargo test --locked -p nazo-state --all-features --test byte_memory
   cargo clippy --locked -p nazo-state-server -p nazo-state --all-features --lib --tests -- -D warnings
   cargo test --locked -p nazo-state-server --no-default-features --lib client_verb_reuse)
  (cd slim
   cargo test --locked -p nazo-state-server --lib --test client_tracking
   cargo clippy --locked -p nazo-state-server --lib --tests -- -D warnings)
fi
