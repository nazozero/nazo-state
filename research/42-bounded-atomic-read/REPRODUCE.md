# Reproduce the measurements

Linux x86-64, Rust/Cargo 1.100.0, Edition 2024, standard glibc, GNU binutils, a C compiler and Python 3.12 were used. The recorded host reported AMD EPYC 9V74 and Linux 6.18.64. Guest CPU affinity was available, physical CPU exclusivity was unverified. Use a local directory with enough temporary storage. The repository checkout containing this report is the starting directory. The released service uses the locked default release features. Separate test and diagnostic builds can use additional features.

```sh
export RUSTUP_TOOLCHAIN=1.100.0
ROOT=$(pwd)
P="$ROOT/research/42-bounded-atomic-read"
D=$(mktemp -d)
git worktree add --detach "$D/base" d7277dd69e06aa0a63a5c1ddb7aa4e4d6e60fd6a
```

The recorded baseline inputs are listed in [baseline-blobs.json](build/baseline-blobs.json).

```sh
git worktree add --detach "$D/candidate" 7c0a1e827133bef9bf99c7d1ddb2b9c0f8ce423f
for tree in "$D/base" "$D/candidate"; do
  cargo fetch --manifest-path "$tree/Cargo.toml" --locked
  cargo fetch --manifest-path "$tree/research/75-service/Cargo.toml" --locked
done
mkdir "$D/bin"
taskset -c 0,1 python3 "$P/build/measure.py" "$D/base" "$D/candidate" "$D/bin" cand base base cand cand base
python3 "$P/build/elf.py" base "$D/bin/base" finish "$D/bin/cand"
export RUST_TEST_THREADS=2
cargo test --offline --locked --manifest-path "$D/candidate/Cargo.toml" --all-features
cargo test --offline --locked --manifest-path "$D/candidate/research/75-service/Cargo.toml" --all-features --all-targets
cargo clippy --offline --locked --manifest-path "$D/candidate/Cargo.toml" --all-features --all-targets -- -D warnings
python3 "$P/controls/semantic-negatives.py" "$D/candidate" --cpu 4 --target-dir "$D/neg-target"
python3 "$P/controls/wire.py" "$D/bin/cand" "$D/base/research/75-service"
```

The lockfile and toolchain must be populated in the offline cache before running the measurements. Empty target dirs force rebuilds of dependencies and service. User+system CPU and peak RSS come from wait4; elapsed time covers the cargo process. Job and CPU pinning are in the invocation. Explicit test thread count also permits child-process ACK fixtures to run with the expected libtest output on single-vCPU affinity.

```sh
export B="$D/bin/base" C="$D/bin/cand" OUT="$D/service"
mkdir "$OUT"
gcc -O2 -shared -fPIC "$P/service/alloc.c" -ldl -o "$OUT/alloc.so"
python3 "$P/service/service.py" --base "$B" --candidate "$C" --harness "$D/base/research/75-service" --out "$OUT/timed.jsonl" --server-core 5 --client-core 6 --rounds 4
python3 "$P/service/service.py" --base "$B" --candidate "$C" --harness "$D/base/research/75-service" --out "$OUT/alloc.jsonl" --alloc "$OUT/alloc.so" --server-core 5 --client-core 6 --rounds 2
python3 "$P/service/summarize.py" "$OUT/timed.jsonl" "$OUT/alloc.jsonl" > "$OUT/RESULTS.md"
python3 "$P/service/small_panel.py" --base "$B" --candidate "$C" --harness "$D/base/research/75-service" --out "$OUT/long-small.jsonl" --server-core 5 --client-core 6 --rounds 6 --ops 262144
python3 "$P/service/small_panel.py" --same-only --base "$B" --candidate "$C" --harness "$D/base/research/75-service" --out "$OUT/long-same.jsonl" --server-core 5 --client-core 6 --rounds 6 --ops 262144
python3 "$P/service/verify.py" "$OUT"
python3 "$P/service/wide.py" "$B" "$C" "$D/base/research/75-service" --server 7 --client 8 --ops 640 > "$OUT/wide.jsonl"
CARGO_TARGET_DIR="$D/native-target" python3 "$P/native/run.py" --crate "$D/candidate" --output "$D/native" --with-p10 --dynamic-name read_many_dyn --cpu 3 --rounds 12
python3 "$P/native/summarize.py" "$D/native" > "$D/native/TABLES.md"
```

For each superseded arm, start another worktree at the baseline and apply the corresponding patch under `variants/` using `git apply`. Patches reproduce the deployed code and the staged backend adapters; v1 only built the deployed service for transfer into the matrix. None of the older variants is needed to use the research candidate. The final service and pair share the exact same core blob. Wide-key runs used 256 measured requests per shape/process for v1/v2 and 640 for v3/pair/finish. The initial v1 clean-build timing was split into two uninterrupted command invocations; the duplicate round index in its file is retained as recorded. Each row is one independent empty-target build.

The service [method](service/METHOD.md) specifies quantile ranks and warmup, the [native method](native/README.md) documents the original P10 function and its temporary control copy. The native programs use prebuilt input references, one table per scenario and no competing writer. The correctness tests introduce actual competing operations separately. Every raw service row retains the hash or refers to the environment record in its JSONL file. Absolute source and target paths can affect ELF identifiers when rebuilding elsewhere.
