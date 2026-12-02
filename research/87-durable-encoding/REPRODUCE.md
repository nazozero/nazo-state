# Reproduce

Use a checkout containing this research directory and the original af3f425 source files. The E branch itself starts at af3f425. The two native executables are constructed in a scratch directory. No checkout file is patched. The writer requires Rust 1.100.0 commit 0ef1bc386059596dada8fb65b50425aab2ea637a, Edition 2024. Use Linux x86_64, a C compiler, patch, Python 3.10+, LZ4 1.10.0, libzstd 1.5.7 and Linux procfs for all parts. Use a filesystem you intend to measure for E87_WORK; ordinary /tmp can be tmpfs.

From the repository root with the pinned Rust binaries on PATH:

```sh
set -eu
repo=$(pwd)
lab="$repo/research/87-durable-encoding"
export E87_WORK=$(mktemp -d -p "$repo")
export PYTHONDONTWRITEBYTECODE=1
rustc -Vv
cargo -V
df -T "$E87_WORK"
python3 "$lab/engine/build.py" "$repo" "$E87_WORK"
python3 "$lab/engine/controls.py" "$E87_WORK"
sh "$lab/native-types/run.sh" "$E87_WORK" | diff - "$lab/native-types/receipt.txt"
python3 "$lab/engine/check_evidence.py"
python3 "$lab/engine/diagnose.py" "$E87_WORK"
python3 "$lab/engine/matrix.py" "$E87_WORK" "$E87_WORK/native.csv"
python3 "$lab/engine/summarize.py" "$E87_WORK/native.csv"
rustc --edition=2024 -O "$lab/theory/frame_model.rs" -o "$E87_WORK/frame-model"
"$E87_WORK/frame-model" | diff - "$lab/theory/frame_model.txt"
cargo run --release --locked --manifest-path "$lab/sources/codec-writes/Cargo.toml" --target-dir "$E87_WORK/writes" | diff - "$lab/sources/codec-writes/callbacks.tsv"
CPU_ID=5 bash "$lab/codec/reproduce.sh" "$E87_WORK/codec-receipts"
python3 "$lab/checkpoint/checkpoint_codec.py" "$E87_WORK/probe-v1" --workdir "$E87_WORK" --trials 3 > "$E87_WORK/archives.jsonl"
python3 "$lab/checkpoint/summarize.py" "$E87_WORK/archives.jsonl"
cargo build --release --locked --manifest-path "$lab/intern/Cargo.toml" --target-dir "$E87_WORK/intern-target"
taskset -c 5 python3 "$lab/intern/run.py" "$E87_WORK/probe-v1" "$E87_WORK/intern-target/release/nazo-e-snapshot-intern" "$lab/checkpoint" "$E87_WORK/intern-receipts"
(cd "$lab" && sha256sum -c SHA256SUMS)
```

Select an available CPU ID when 5 is outside the process's affinity. With dependencies already in Cargo's cache, CARGO_NET_OFFLINE=true may be set. The source byte IDs and Cargo.lock are checked before building. Binary hashes identify the original executions; rebuilding under a different absolute path or linker can change a binary hash. Recompute timing on your host. The native matrix intentionally generates fresh OS-random raw values, shares a corpus across methods within each pair and records its SHA-256; those raw corpora are not archived. Native row dimensions, workload, assertions and counts reproduce, not physical timings, scheduling, exact file hashes for fresh entropy or powers of hardware. The codec corpus, including known-distribution negative controls, is reproducible.

The collision/EOF/short-header checks in different substudies cover different evidence layers. An LD_PRELOAD helper returns EIO only after real fdatasync succeeds in a controlled child. SIGKILL is an OS process crash. Neither experiment removes power from the medium. Warm OS-cache recovery and userspace/guest accounting are reported explicitly. Shell scripts in the research tree can be invoked using bash.
