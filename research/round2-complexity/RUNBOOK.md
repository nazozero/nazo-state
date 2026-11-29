# Reproduction and measurement admission

## Correctness

Use exact Rust 1.100.0, Edition 2024. The root engine source is unchanged from the frozen baseline. The nested prototype is its own workspace and only optionally links the baseline; its core has no third-party dependencies.

```sh
cargo +1.100.0 test --all-features --locked
cargo +1.100.0 fmt --manifest-path research/round2-complexity/prototype/Cargo.toml --check
cargo +1.100.0 clippy --manifest-path research/round2-complexity/prototype/Cargo.toml --all-targets --features engine-control --locked -- -D warnings
cargo +1.100.0 test --manifest-path research/round2-complexity/prototype/Cargo.toml --features engine-control --locked
python research/round2-complexity/scripts/verify_model.py
python research/round2-complexity/scripts/verify_locality.py
```

The Python checker CLIs may have help/options documented in their source. Do not overwrite retained results without preserving the previous checkpoint.

## Source-frozen exploratory screen

Publish all code and this runbook before executing the matrix. No search, test, compilation, or second timing process may run alongside it in this investigation. Other host tenants are not controlled, so this is still **exploratory**, not a formal isolated-hardware benchmark.

```sh
python research/round2-complexity/scripts/build_screen.py
python research/round2-complexity/scripts/run_screen.py --rounds 3 --operations 131072 --cpu 4
```

The declared matrix is 228 separate sequential processes: 3 parameter pairs, 4 read/write ratios, 3 repetitions, six common variants plus one additional six-group code for k=3,d=1. All order/operation seeds, source and binary identities, every row, constructor time, shared support capacity, final drain, sampled latencies and complete-child CPU usage are retained. The build script rejects uncommitted source and records the actual command, exact compiler, RUSTFLAGS, Cargo.lock/source hashes and output binary hash. The runner checks that manifest before executing. Each result and its losslessly compressed raw samples are flushed and synced before the next process; timeout, parse and checksum failures are persisted before stopping.

Raw samples are `(operation_index, nanoseconds)` pairs in their original order. `screen.samples.jsonl` stores unsigned varints for index deltas and nanoseconds, compressed with zlib and base64-encoded, plus an uncompressed SHA256. `decode_samples` in the runner reconstructs the exact pairs; the operation seed reconstructs read/write kind and flush position. This preserves every measured sample without committing a large expanded trace. The runner verifies an exact encode/decode round-trip before writing each row.

Primary descriptive throughput uses `operations / (active_ns + drain_ns)`; active-only timing is supplementary. Constructor and required support preparation remain separately visible and can be added for a lifecycle total. The 64-bit timed-read digest is a checksum, not a collision-free correctness proof. Final slots are checked individually against the independently computed state; small-basis and differential tests provide separate correctness evidence.

These are pre-resolved, fixed-slot u64 XOR operations, with no TTL, concurrency, deletion or durability. `nazo` uses the unchanged generic store with one shard, real hashing/locking and the same returned scalar/XOR effect; it is a contextual complete-engine path, not an equal-mechanism control and not an engine-versus-engine result. `direct` is the required equal resolved-index control. Pair/group parity is established prior art. Valkey and Kevy are deliberately not entered into this restricted-code ranking as though the code offered their services.

All variants receive the same precomputed trace and initial values. Setup includes store construction and initial hint formation; shared shape construction is separately measured and only required for eager/lazy at runtime. The common trace and oracle are harness costs, not data-structure memory. The process CPU usage includes these costs and cannot be divided into an alleged hot-path CPU cost.

One independently randomized offset in each 32-operation block is clocked, using a separate SplitMix stream with the recorded seed shared by all variants. Fixed phase sampling was rejected before any matrix because it aliases the lazy flush period. Each row also records the model's active flush count and sampled flush count. Total active wall time includes sampling overhead, trace iteration, digest arithmetic and dispatch. Read/write sample counts are separate. Tiny sample-tail percentiles are descriptive and cannot establish a stable P99.9; maximums are sampled maximums. Drain time is charged independently. No timing outliers are removed. Hash seeds in the baseline use its normal randomized hasher; no hidden fast-hasher substitution occurs.

Capacity bytes count actual Vec capacities and object sizes, excluding allocator metadata/rounding. Baseline capacity is unavailable and is written as null. Hot-path prototype operations allocate no new heap storage by construction: support arrays are fixed, scalar updates do not allocate, and the lazy Vec flushes before exceeding its reserved limit. This is a source invariant, not an allocator-call profiler measurement. Hint and pending-log counts are exact model counts from the trace, not cache-line/DRAM/PMU measurements. There are no synchronization atomics in the sequential code kernels; this does not eliminate synchronization from a future concurrent engine.

## Formal measurement remains blocked

Admission requires verifiable exclusive physical cores (including SMT siblings), known NUMA/memory placement, PMU access, compiler/build manifests, and no competing experiments. This host exposes neither verifiable physical reservation/topology nor usable hardware-cycle events. `taskset` pins a virtual affinity and cannot satisfy the missing conditions. The binary deliberately has no formal mode.

Required future metrics remain unmeasured here: cycles, retired instructions, cache/TLB events, actual allocator call counts, coherent atomic traffic and multicore/NUMA scaling. A surviving generic engine must additionally preserve exact TTL, native borrowing, once-only callbacks, transactions and synchronous recovery before Baseline/Valkey/Kevy comparisons. Document Valkey's C toolchain separately; Rust controls all use 1.100.0.

## Interrupted run

The manifest names the source/binary and exact randomized job order. Completed JSONL rows are individually durable. Preserve the partial file and failure reason; never summarize it as complete. A fresh run must use a new output filename and retain any partial run as diagnostic evidence. A solver's `prepared_not_completed` or timeout state is likewise unresolved.
