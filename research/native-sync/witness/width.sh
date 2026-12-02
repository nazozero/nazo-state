#!/usr/bin/env bash
set -euo pipefail
cd "${1:?stage}"
stage=$PWD
export CARGO_HOME="$stage/cargo" RUSTUP_HOME="$stage/rustup" PATH="$stage/cargo/bin:$PATH"
mkdir four eight
for a in four eight; do tar -xf v2.tgz -C "$a" --strip-components=1; done
sed -i 's/const LANES: usize = 4;/const LANES: usize = 8;/' eight/src/parallel_journal.rs
grep -F 'const LANES: usize = 8;' eight/src/parallel_journal.rs
for a in four eight;do
    cargo +1.100.0 build -j3 --locked --release --manifest-path "$a/research/parallel-batched/Cargo.toml" --target-dir "$stage/$a-target" --features parallel --bin parallel-batched-bench --bin witness-loss
    python3 "$a/research/parallel-batched/loss-witness.py" "$stage/$a-target/release/witness-loss" "$stage/$a-loss" 
done
# Cross-width opening must reject both initialized directories; each original still reads correctly.
python3 - <<'PY'
import subprocess,json
for own,other in [("four","eight"),("eight","four")]:
 p=own+"-loss/worker"
 def read(which):return json.loads(subprocess.check_output(["./"+which+"-target/release/witness-loss",p,"worker","read"]))
 bad=read(other);good=read(own)
 assert not bad["ok"] and good==dict(ok=True,values=[1,2]),(bad,good)
 print(own,bad,good,flush=True)
PY
python3 width.py "$stage/four-target/release/parallel-batched-bench" "$stage/eight-target/release/parallel-batched-bench" "$stage/results"
