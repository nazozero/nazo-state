#!/usr/bin/env bash
# Run from the repository root with an already-built Valkey 9.2.1 executable.
# Every process tree shares the same CPU budget. Phases run sequentially.
# Do not commit, edit measurement inputs or replace executables during this run.
# Documentation/analysis edits are allowed. Freeze checks occur at boundaries;
# they cannot detect an input changed and restored within a measurement phase.
set -euo pipefail
valkey_binary=${1:?usage: bash benchmarks/scripts/full_study.sh /absolute/path/to/valkey-server [output-directory]}
study_output=${2:-benchmarks/results}
study_cpus=${STUDY_CPUS:-0-7}
mkdir -p -- "$study_output"
freeze_manifest="$study_output/full-study-freeze.json"
python3 benchmarks/scripts/verify_study.py capture "$freeze_manifest" --valkey-server "$valkey_binary"

cargo build --release --locked --manifest-path benchmarks/Cargo.toml --target-dir benchmarks/target --bins
python3 benchmarks/scripts/verify_study.py seal "$freeze_manifest"
python3 - "$study_output" "$study_cpus" "$valkey_binary" <<'PY'
import datetime, hashlib, json, os, pathlib, subprocess, sys
root = pathlib.Path.cwd()
paths = [root / 'benchmarks/target/release' / binary for binary in ('nazo-state-bench', 'soak', 'checkpoint_soak')]
paths += [root / 'benchmarks/scripts/full_study.sh', root / 'benchmarks/scripts/study.py', pathlib.Path(sys.argv[3])]
metadata = {
    'started_at_utc': datetime.datetime.now(datetime.timezone.utc).isoformat(),
    'git_head_at_start': subprocess.check_output(['git', 'rev-parse', 'HEAD'], text=True).strip(),
    'rustc': subprocess.check_output(['rustc', '-Vv'], text=True),
    'build_environment': {name: os.environ.get(name) for name in
                          ('RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_PROFILE_RELEASE_DEBUG',
                           'CARGO_PROFILE_RELEASE_LTO', 'CARGO_PROFILE_RELEASE_CODEGEN_UNITS')},
    'cpus_entire_process_tree': sys.argv[2],
    'files_sha256': {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in paths},
    'soak': {'engines': ['nazo','kevy','valkey'], 'seconds_per_window': 30, 'windows': 10,
             'same_engine_retained': True, 'workers_restart_between_windows': True,
             'workload': 'churn', 'threads': 8, 'shards': 1024, 'keys': 65536,
             'payload': 64, 'ttl_ms': 20, 'maintenance_ms': 100, 'sample_every': 64},
    'checkpoint_soak': {'seconds': 60, 'threads': 8, 'keys': 1024, 'checkpoint_ms': 5000},
}
(pathlib.Path(sys.argv[1]) / 'full-study-environment.json').write_text(json.dumps(metadata, indent=2) + '\n')
PY
for phase in core inline read-best txn-tuning oversubscribed hot large pipeline paced durable; do
    python3 benchmarks/scripts/verify_study.py check "$freeze_manifest"
    measure_seconds=2
    if [[ "$phase" == durable ]]; then measure_seconds=5; fi
    python3 benchmarks/scripts/study.py --phase "$phase" \
        --valkey-server "$valkey_binary" --output "$study_output/$phase.jsonl" \
        --cpus "$study_cpus" --rounds 3 --seconds "$measure_seconds" --warmup 0.5
    python3 benchmarks/scripts/verify_study.py check "$freeze_manifest"
done

# A single retained engine per invocation; workers restart between 30s windows.
for engine in nazo kevy valkey; do
    python3 benchmarks/scripts/verify_study.py check "$freeze_manifest"
    printf 'Retained-state observation: %s, ten 30-second windows\n' "$engine"
    taskset -c "$study_cpus" benchmarks/target/release/soak \
        --engine "$engine" --workload churn --threads 8 --shards 1024 \
        --keys 65536 --payload 64 --ttl-ms 20 --maintenance-ms 100 \
        --warmup 1 --seconds 30 --repetitions 10 --sample-every 64 \
        --io-threads 4 --valkey-server "$valkey_binary" --directory benchmarks/work \
        > "$study_output/soak-$engine.jsonl"
    python3 benchmarks/scripts/verify_study.py check "$freeze_manifest"
done
python3 benchmarks/scripts/verify_study.py check "$freeze_manifest"
printf 'Concurrent durable checkpoint observation: 60 seconds\n'
taskset -c "$study_cpus" benchmarks/target/release/checkpoint_soak \
    --seconds 60 --threads 8 --keys 1024 --checkpoint-ms 5000 \
    > "$study_output/checkpoint-soak.jsonl"
python3 benchmarks/scripts/verify_study.py check "$freeze_manifest"
