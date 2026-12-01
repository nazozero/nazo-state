# Round 81 reproduction

Run in a fresh Linux work directory; Python 3.12+, Rust 1.100.0, GCC and redis-py 6.4.0. No privileged device or special filesystem is required. Baseline is fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746; candidate source is 957598d (final evidence commit only adds reports/scripts/evidence). Default safe hashes and 64 shards are unchanged. Never run timing and injected diagnostics concurrently on one site.

## Build

From the candidate repository root, set an absolute output directory and build the baseline separately. Use the same toolchain/cache/environment for both. The measured environments used cached dependencies and --offline; first install/fetch these dependencies if necessary.

```sh
set -eu
ROOT="$PWD"
OUT=/tmp/nazo81-reproduction
mkdir -p "$OUT/baseline"
git archive fc14d56a134fd7b1e6bc7bfaaa3b002c96fea746 Cargo.toml Cargo.lock src tests research/75-service | tar -x -C "$OUT/baseline"
cargo +1.100.0 build --locked --offline --release --manifest-path "$OUT/baseline/research/75-service/Cargo.toml" --bin nazo-service-research
cp "$OUT/baseline/research/75-service/target/release/nazo-service-research" "$OUT/baseline-release"
cargo +1.100.0 build --locked --offline --release --manifest-path research/75-service/Cargo.toml --features io-isolation --bin nazo-service-research
cp research/75-service/target/release/nazo-service-research "$OUT/isolate-release"
cargo +1.100.0 build --locked --offline --release --manifest-path research/75-service/Cargo.toml --features study,io-isolation --bin nazo-service-research --bin native79
cp research/75-service/target/release/nazo-service-research "$OUT/isolate-study"
cp research/75-service/target/release/native79 "$OUT/native79"
gcc -O2 -shared -fPIC research/75-service/round78/gate.c -pthread -o "$OUT/gate.so"
gcc -O2 -shared -fPIC research/75-service/round77/sync_probe.c -o "$OUT/count.so"
gcc -O2 -shared -fPIC research/75-service/round77/sync_error.c -o "$OUT/error.so"
gcc -O2 -shared -fPIC research/75-service/round81/cost81.c -o "$OUT/cost.so"
```

Manifest release profile uses thin LTO / codegen-units=1. Edition 2024. Candidate is feature opt-in, not a default behavior change. The initial prototype is reconstructable by applying prototype-oneshot.patch to the final isolated.rs in a separate copy; final study ELF also permits NAZO81_ONESHOT=1 for the direct registration ablation.

## Correctness and causal controls

A CPUs: server361/client362/writer364. B:253/254/256. Choose available CPUs in another environment and record them. Both candidate server threads inherit the *same* server CPU. The scripts acquire /tmp/nazo-state-round5-timing.lock themselves; do not wrap those scripts in a second flock of that path.

```sh
Q=research/75-service/round81
CORE=361
CLIENT=362
WRITER=364
python3 "$Q/check81.py" --candidate "$OUT/isolate-study" --preload "$OUT/gate.so" --core "$CORE" --client "$CLIENT" --panel gate --rounds 3 --output "$OUT/gate.jsonl"
python3 "$Q/check81.py" --candidate "$OUT/isolate-release" --preload "$OUT/gate.so" --core "$CORE" --client "$CLIENT" --panel semantic --output "$OUT/semantic.jsonl"
python3 "$Q/regress81.py" --candidate "$OUT/isolate-release" --fixture "$OUT/native79" --error "$OUT/error.so" --gate "$OUT/gate.so" --core "$CORE" --client "$CLIENT" --output "$OUT/regress.jsonl"
cargo +1.100.0 test --locked --offline
cargo +1.100.0 test --locked --offline --all-features
cargo +1.100.0 test --locked --offline --all-features --manifest-path research/75-service/Cargo.toml
cargo +1.100.0 check --locked --offline --all-features --all-targets --manifest-path research/75-service/Cargo.toml
```

Admission control reuses the inherited injector with MOD fault narrowed to output interest (the control PING no longer requires a MOD in level mode):

```sh
python3 - "$OUT" <<'PY'
import sys
from pathlib import Path
s=Path('research/75-service/round79/admission79.c').read_text()
old='op==EPOLL_CTL_MOD&&injected("mod")'
assert old in s
s=s.replace(old,'op==EPOLL_CTL_MOD&&event&&(event->events&EPOLLOUT)&&injected("mod")')
(Path(sys.argv[1])/'admission81.c').write_text(s)
PY
gcc -O2 -shared -fPIC "$OUT/admission81.c" -ldl -o "$OUT/admission.so"
python3 "$Q/admission81.py" --binary "$OUT/isolate-release" --preload "$OUT/admission.so" --core "$CORE" --output "$OUT/admission.jsonl"
```

## Matched workload and resource checks

```sh
A="--baseline $OUT/baseline-release --candidate $OUT/isolate-release --core $CORE --client $CLIENT --writer $WRITER"
python3 "$Q/perf81.py" $A --panel count --preload "$OUT/count.so" --cases same,set64 --rounds 1 --output "$OUT/count.jsonl"
python3 "$Q/perf81.py" $A --panel open --seconds 24 --rate 5000 --rounds 3 --output "$OUT/open.jsonl"
# A measured same; B measured set64. Do not mislabel as both workloads on both sites.
python3 "$Q/perf81.py" $A --panel batch --cases same --commands 100352 --rounds 3 --output "$OUT/batch.jsonl"
python3 "$Q/cost81.py" $A --study "$OUT/isolate-study" --preload "$OUT/cost.so" --output "$OUT/cost.jsonl"
python3 "$Q/memory81.py" --baseline "$OUT/baseline-release" --candidate "$OUT/isolate-release" --core "$CORE" --client "$CLIENT" --output "$OUT/memory.jsonl"
python3 "$Q/lifecycle81.py" $A --output "$OUT/lifecycle.jsonl"
flock /tmp/nazo-state-round5-timing.lock python3 "$Q/receipt81.py" --site A --source "$ROOT" $A --study "$OUT/isolate-study" --output "$OUT/receipt.json"
python3 "$Q/analyze81.py"
```

analyze81.py summarizes the checked-in evidence directory, not the fresh output directory; rename/copy the newly generated A/B result files if intentionally generating a new separate report. Reproduction outputs use exclusive creation to avoid silently replacing evidence. Receipt paths/raw CRLF hashes can differ; canonical LF source identities must match. A separate prototype screen used a 100ms kernel queue sampler; final normal runs use 1s. The retained prototype results are not pooled into the final table.

