# Same-PID ordinary-memory mechanism control — V2

This is a bounded causal diagnostic for P2's unresolved ordinary-memory gate. It is **not** a replacement for final complete-engine acceptance. It compiles full, unmodified `src/store.rs` files from af3f425, P2 and reader-reservation commit `333cf679e4797ab92d63154ae1ae3319a92d9460` into one ELF. A and C are duplicate module definitions of baseline source; B is P2; D is the reader prototype using its unchanged ordinary `Exclusive` entry points. The compiler may merge identical A/C machine code. No production source is modified.

## Fixed identities

`source-manifest.json` binds the three complete source copies to their commits and SHA-256 digests. `prepare.py` extracts them using `git show` and checks expected hashes. It also verifies that the **Store source only** in S4 `45b5154` and A2 `7d7c39b` equals baseline. It does not assert that their durability wrappers, background activity, or final ELF layouts are equivalent.

`Cargo.lock` fixes dependencies. Rust 1.100.0, Edition 2024; release profile uses thin LTO, one codegen unit and debug symbols. The runner binds every result directory to one exact ELF hash and source/input hashes and rejects nonempty output directories.

## What is controlled

- One real default `RandomState` per PID, cloned into all four stores. The hash is not replaced by a weak or fixed public hash. Salt is not printed.
- Identical keys, insertion order and capacity; the program compares the **actual complete shard, bucket index and table capacity map** of all four stores before measurement. Only noncryptographic fingerprints of those maps are printed, not salted full key hashes.
- Persistent worker threads run all phases. Each phase has a start barrier, completion barrier, and separate verification barrier. Work is fixed by operation count; no external FIFO or timed stop condition.
- Every measured slot has a fixed warmup, then resets all values outside measurement. Slot order alternates ABBA/BAAB between blocks, and A/B, A/C and A/D pair order and workload order rotate. Reset does not move existing entries or resize the table.
- All keys are `[u8;16]`; values are native `[u64;8]`, exactly 64 bytes. This removes caller-owned Vec allocation from this mechanism test. It does not reproduce the older Vec-valued acceptance harness.
- Four workloads: ordinary `read`, changing-generation `changing_write`, pseudorandom `mixed50`, and two-key `tx2`. Each caller owns disjoint logical keys spread over shared physical shards. This retains ordinary shard contention while giving a deterministic full-state and returned-value oracle. It does not claim a shared-logical-key linearizability stress test.
- Reads consume the first and last words under the real borrow callback, with `black_box`; writes replace all 64 bytes. Transactions read both counters and publish +1/-1 changes. Every measured slot verifies all 64 bytes of all values plus every caller's operation-return checksum against an off-timer sequential simulation.

## Measurements and limits

There is **no per-operation timer** or latency histogram. Each phase reports fixed operations, wall throughput, process CPU nanoseconds per operation and integrity outcomes. `CLOCK_PROCESS_CPUTIME_ID` includes all threads. The measured interval starts immediately before releasing the start barrier and ends at completion, so one release/completion synchronization per phase and a small amount of verification-barrier entry are included. Warmup, reset, oracle simulation, source/layout checks and JSON output are outside that interval.

No RSS/PSS ranking is made: four stores and all request plans are deliberately resident simultaneously. There is no durability or P95/P99/P99.9 claim. Thread count 1 and 4 are separate PIDs; hash identity is controlled within each PID, not across them. `taskset` restricts affinity but does not prove exclusive CPUs. Missing cgroup observations are recorded as unavailable, never zero throttling.

A/C is a source-identical control for store instance/layout/order variability. Its ratio is **not subtracted** from A/B. Distinct code addresses, LLVM specialization and memory placements remain possible causes. Even identical results do not establish zero regression for the default constructors or final application ELF.

## Reproduce

From this directory, on a checkout that contains the four recorded commit objects:

```bash
python prepare.py
cargo +1.100.0 build --release --offline --locked
python run.py --out results/fixed-001 --threads 1,4 --ops 262144 --rounds 3
```

If historical commits live in separate local repositories, pass `--baseline-repo`, `--p2-repo`, `--s4-repo`, `--a2-repo`, and `--reader-repo` to `prepare.py`. Complete verified baseline/P2/reader copies are retained here, so building this harness does not require fetching old archives. Do not run `cargo fmt` recursively over the frozen modules; format `src/main.rs` with `rustfmt --edition 2024 --config skip_children=true`.

The environment used for compile-only verification has the toolchain at `/workspace/scratch/f24e11454917/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin` and `CARGO_HOME=/workspace/scratch/f24e11454917/toolchain/cargo`. These paths are environment receipts, not portable requirements.

`--cpus` adds a `taskset -c` mask. `--plan-only` writes the finite plan without executing the ELF. The root researcher schedules executions to avoid overlapping other benchmarks. The default scope is exactly 144 measured and 144 warmup phases per PID; no adaptive retries, extra favorable rounds or removal of unfavorable phases. Runtime failures retain partial evidence and stop. `summary.json` and `SUMMARY.md` report each predeclared block separately.

## Current delivery state

V2 adds D and enables the harness `persistence` feature so the prototype reservation definitions participate in compilation; it does not instantiate durable wrappers or use them from ordinary operations. Default features enforce this setting. V1 A/B/C source/build receipts are retained in `history/v1`; root performed only small V1 runtime qualifications and no formal timing matrix before this revision. Those qualifications do not qualify the V2 ELF. **V2 is compile-only at handoff; root schedules its qualification and finite measurement plan.** Source inspection and compilation do not substitute for a completed runtime oracle.
