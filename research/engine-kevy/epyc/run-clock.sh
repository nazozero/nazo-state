#!/usr/bin/env bash
set -euo pipefail
cd "${1:?study stage}"
stage=$PWD
export CARGO_HOME=$stage/cargo RUSTUP_HOME=$stage/rustup PATH=$stage/cargo/bin:$PATH
tar -xf fdriver.tgz
f=$stage/docs/convergence/21102/evidence/memory
tar -xf parent.tgz
tar -xf lazy.tgz
ln -s parent final1
ln -s lazy delclock
cargo +1.100.0 fetch --locked --manifest-path parent/Cargo.toml
python3 build_route.py "$f/native.rs" "$stage" final1 delclock
bash delete-clock/build-proof.sh "$stage" "$f/native.rs" proof
python3 - <<'PY'
import os,pathlib
p=pathlib.Path("delete-clock/confirm.py")
s=p.read_text();cpus=sorted(os.sched_getaffinity(0))
s=s.replace('"20",str(path)',f'"{cpus[0]}",str(path)').replace("affinity(0,{21})",f"affinity(0,{{{cpus[-1]}}})")
pathlib.Path("confirm-affinity.py").write_text(s)
PY
python3 confirm-affinity.py "$f" "$stage" results
