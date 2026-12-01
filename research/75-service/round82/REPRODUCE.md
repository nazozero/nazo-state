# Round82 reproduction

Use a fresh Linux checkout of this checkpoint. Python3.12+, Rust1.100.0, GCC and inherited redis-py6.4.0. No privileged device is needed. Output paths must be absolute and initially absent for JSONL commands; scripts fail instead of overwriting evidence. Commands below reproduce only this round, not the historical matrices.

~~~sh
set -eu
ROOT="$PWD"
OUT=/tmp/nazo82-reproduction
mkdir -p "$OUT"
Q=research/75-service/round82
Q81=research/75-service/round81
cargo +1.100.0 build --locked --offline --release --manifest-path research/75-service/Cargo.toml --features cost-study,io-isolation --bin nazo-service-research --bin native79
cp research/75-service/target/release/nazo-service-research "$OUT/cost-final"
cp research/75-service/target/release/native79 "$OUT/native79"
gcc -O2 -shared -fPIC "$Q/cost82.c" -o "$OUT/cost.so"
gcc -O2 -shared -fPIC "$Q/eintr82.c" -o "$OUT/eintr.so"
gcc -O2 -shared -fPIC research/75-service/round78/gate.c -pthread -o "$OUT/gate.so"
gcc -O2 -shared -fPIC research/75-service/round77/sync_error.c -o "$OUT/error.so"
~~~

Install/fetch dependencies before using --offline if caches are absent. No RUSTFLAGS/target-cpu override. All timed or fault-injected scripts acquire /tmp/nazo-state-round5-timing.lock internally; do not wrap them in another flock. Build/check outside measurement windows. Do not overlap independent study loads on the same guest.

A used server361/client362/writer364; B used253/254/256. Choose available CPUs elsewhere and retain the receipt. Both isolated threads inherit the server's single CPU. Reproduction mode selection is internal to panel82: inline, lane (existing isolation), quiet (study-only notification suppression).

A final panel:
~~~sh
CORE=361; CLIENT=362; WRITER=364
python3 "$Q/handoff82.py" --binary "$OUT/cost-final" --core "$CORE" --rounds 3 --output "$OUT/handoff-final-a.jsonl"
python3 "$Q/panel82.py" --binary "$OUT/cost-final" --core "$CORE" --client "$CLIENT" --writer "$WRITER" --writes 0 --modes inline,lane --rounds 3 --output "$OUT/network-a.jsonl"
python3 "$Q/diag82.py" --binary "$OUT/cost-final" --core "$CORE" --client "$CLIENT" --writer "$WRITER" --reads 25024 --rate 5000 --writes 200 --rounds 3 --preload "$OUT/cost.so" --output "$OUT/diag-a.jsonl"
python3 "$Q/wake82.py" --binary "$OUT/cost-final" --core "$CORE" --client "$CLIENT" --preload "$OUT/eintr.so" --output "$OUT/wake-a.jsonl"
NAZO82_QUIET=1 python3 "$Q81/regress81.py" --candidate "$OUT/cost-final" --fixture "$OUT/native79" --error "$OUT/error.so" --gate "$OUT/gate.so" --core "$CORE" --client "$CLIENT" --output "$OUT/regress-a.jsonl"
python3 "$Q/receipt82.py" --site A --source "$ROOT" --binary "$OUT/cost-final" --core "$CORE" --output "$OUT/receipt-a.json"
~~~

B final panel (separate guest, same source and toolchain):
~~~sh
CORE=253; CLIENT=254; WRITER=256
NAZO82_QUIET=1 python3 "$Q81/check81.py" --candidate "$OUT/cost-final" --preload "$OUT/gate.so" --core "$CORE" --client "$CLIENT" --panel gate --rounds 1 --output "$OUT/gate-b.jsonl"
python3 "$Q/panel82.py" --binary "$OUT/cost-final" --core "$CORE" --client "$CLIENT" --writer "$WRITER" --writes 960 --rounds 3 --output "$OUT/mixed-b.jsonl"
cargo +1.100.0 test --locked --offline --manifest-path research/75-service/Cargo.toml --features cost-study,io-isolation --bin nazo-service-research
cargo +1.100.0 check --locked --offline --all-features --all-targets --manifest-path research/75-service/Cargo.toml
cargo +1.100.0 check --locked --offline --manifest-path research/75-service/Cargo.toml --bin nazo-service-research
python3 "$Q/receipt82.py" --site B --source "$ROOT" --binary "$OUT/cost-final" --core "$CORE" --output "$OUT/receipt-b.json"
~~~

Format check on A:
~~~sh
rustfmt +1.100.0 --edition 2024 --check --config skip_children=true research/75-service/src/main.rs research/75-service/src/isolated.rs research/75-service/round82/handoff82.rs
~~~

Checked-in evidence validation and deterministic report generation:
~~~sh
python3 research/75-service/round82/verify82.py
python3 research/75-service/round82/summarize82.py
~~~

The summary consumes checked-in evidence, not arbitrary fresh OUT. Keep a reproduction separate or explicitly copy its renamed files to a separate checkout. Two sites have distinct ELF hashes; comparisons never mix those ELFs. Receipt maps include all source/bin files, though only nazo-service-research is the measured target. A's unbuilt journal80.rs was rustfmt-formatted; it differs from B/checkout but is not a service compiler input. All measured service/core inputs match the committed canonical-LF hashes.

smoke-a.jsonl contains six earlier small service smoke processes before the EINTR-safe preobtained-Done refinement. It is retained separately, never pooled with the final gate/performance results.
