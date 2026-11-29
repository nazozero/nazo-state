# Internal independent code and measurement-method review

Date: **2026-11-29**. The reviewer did not write the Rust implementation or the
screening driver. This review follows the separately frozen mathematical review;
`REVIEW-MODEL.md` and its checker/evidence were not modified.

**Disposition:** no outstanding implementation or recording blocker was found
for the **declared exploratory, sequential, fixed-slot screen** at the source
hashes below, after the corrections recorded here. Publish the source freeze,
build with the controlled script, and run on that same frozen HEAD. This is not
admission to a formally isolated hardware experiment, a general engine
comparison, or a main-branch merge.

## Reviewed source identities

Paths are relative to `research/round2-complexity/`.

| File | SHA256 |
| --- | --- |
| `prototype/src/lib.rs` | `2617ba921bd372772cb0993c4bd028f57e35dff53e9ed949f3970755e4148b6c` |
| `prototype/src/bin/screen.rs` | `934a8567e6e5b4a676b08389f008ebed57471242f22f0a01dc133a1400576889` |
| `scripts/run_screen.py` | `771739b006cb71c5650af7bf71df4c4cba8ff7b006122a204c2ae862c1712a50` |
| `scripts/build_screen.py` | `de15f7022c673e0bf312b930c03ae768aba83cc0fa398a75bdc7b40a30fb3fd4` |
| `RUNBOOK.md` | `8edd57922fb3c00936d9bc215d8f6b20db4fd88da2b3dafaf9fb69c62ab93777` |
| `prototype/Cargo.toml` | `d14926fbd663c667bdbcc1df64a313c50169b4fb4ec423f8e5885cb808dc9d54` |
| `prototype/Cargo.lock` | `5df0122cbaf2a66eaa1a17ddedc78d72983de7f5fb96f191cf956a7643848765` |

The relevant baseline `Store::with_shards`, `read`, `update`, and `mutate` paths
were also inspected. This review does not claim to have re-audited the entire
baseline engine or all dependency internals.

## 1. Mathematical equations to executable code

`Shape::new` enumerates all weight-k bitmasks in **numeric mask order**. Its
write support is exactly disjointness with the hint's indexing subset; its hint
read support is exactly containment in the requested subset. Far-data support
uses Johnson distance and the Lucas parity of `C(j-1,d)`. The short-circuit test
`j > d` precedes `j-1`, so the zero-distance case does not underflow.

`binomial_odd(n,r)` is correct for the bounded nonnegative arguments used here.
The eager constructor applies every initial value to its full write support;
updates apply the same XOR delta to the raw word and those hints. Reads implement
the independently verified XOR identity. The library forbids new unsafe code.

The group witness does **not** reuse Python's lexicographic indices blindly.
It stores the actual triples, converts each to a mask, and looks up that mask in
the Rust slot order. `GroupParity::new` verifies complete, nonoverlapping coverage
and legality of every within-group pair. The six groups agree with the exact
finite witness in `evidence/partitions.json`.

Complement-pair lookup by reverse index is valid because complementing all
2k bits reverses numeric mask order and preserves the weight-k universe. This
representation is a valid side-information control for every tested d<k; it
uses a different hint budget from the eager RIR representation.

### Lazy log and final drain

`Lazy` changes the current raw data immediately and records the corresponding
hint delta. A read combines stale hints, current far data, and each pending
delta with `pending_coefficient`. That predicate is the GF(2) closed form already
checked independently: true at distance zero, false for distances 1 through d,
and the far binomial parity otherwise.

The log flushes **before the next push when its length equals its limit**. It
never exceeds the reserved capacity. Flush applies every queued delta to the
hints exactly once and clears the log; it does not apply the delta to raw data
again. Zero deltas and repeated-slot entries remain correct, without implicit
coalescing. `drain()` flushes the final pending entries, and the screen charges
its time before checking the complete final state.

The model's total hint-update count includes the final drain: for this literal
implementation it is `writes * F`, regardless of where the flushes occur.
Pending-entry scan counts follow the same before-push flush convention as the
Rust implementation.

## 2. Correctness checks actually run

The reviewer ran these short checks, without executing `screen`:

```sh
cargo +1.100.0 test --manifest-path research/round2-complexity/prototype/Cargo.toml --features engine-control --locked --offline
cargo +1.100.0 check --manifest-path research/round2-complexity/prototype/Cargo.toml --features engine-control --bin screen --locked --offline
```

All **7 library tests passed**: independent integer/Lucas parity; all small
basis vectors; support counts and forbidden-slot exclusion; eager/lazy/pair
differential histories; mixed-publication failure; stale-hint repair; and
six-group mutation recovery. The final screen source also compiled in the
check step. The exact observed compiler was Rust **1.100.0**, commit
`0ef1bc386059596dada8fb65b50425aab2ea637a`, with LLVM 23.1.5. The nested package
uses Edition 2024.

These tests are separate from the timed-read digest. That digest is a 64-bit
checksum, not a collision-free proof of every intermediate read. The screen's
final state check does compare every final slot exactly to an independently
computed oracle. `RUNBOOK.md` now states this distinction explicitly.

## 3. Blocking findings corrected before the measurement freeze

### Fixed-phase sampling aliased the lazy flush period

The original `i % 32 == 0` schedule was invalid as a representative sample for
the declared all-write cases. A deterministic, timing-free simulation of
131,072 writes gave:

| Variant | Internal flushes | Sampled operations | Sampled flushes under the rejected schedule |
| --- | --- | --- | --- |
| lazy8 | 16,383 | 4,096 | 4,095 |
| lazy64 | 2,047 | 4,096 | 2,047 |

Thus almost all lazy8 samples, and half the lazy64 samples, measured flushing
writes, despite the much smaller fractions of flushing writes in the actual
operation stream. A generic warning about noisy tails would not fix this bias.

The final driver precomputes one separately generated SplitMix offset per
32-operation block. It uses the same sampling seed and positions for every
variant receiving the same workload. It records the sampling rule/seed and
actual model counts of internal and sampled flushes. The declared operation
count is divisible by 32, so every block has the same size and each operation
has the same sampling opportunity. Nonmultiples would create a smaller final
stratum and require care in population-wide statistical interpretation.

### Failure rows could disappear

Originally a timeout, malformed child result, or cross-backend checksum mismatch
could raise before the current row was retained. The corrected runner preserves
stdout/stderr and the failure classification, flushes and fsyncs the row, writes
the failed manifest, and then stops. Request identity, operation counts, and raw
sample counts are checked. Existing main evidence, manifests, and sample
sidecars cannot be overwritten by a fresh invocation.

### Only latency summaries were retained

Originally the actual latency vectors were consumed to produce quantiles and
discarded. The final Rust driver retains `(operation_index, nanoseconds)` for
every sampled operation in a preallocated vector. Formatting and compression
happen after the timed region. The Python runner stores the original ordered
pairs losslessly in a separate JSONL sidecar and verifies encode/decode equality
before accepting each row.

The codec uses unsigned varints for index deltas and nanoseconds, then zlib and
base64. Each record includes its position, count, and a SHA256 of the uncompressed
varint stream. The recorded trace seed permits reconstruction of read/write kind
and lazy-flush position for each retained index. Quantiles can therefore be
recomputed, rather than merely trusted as summary output.

### Drain accounting and build provenance were made explicit

The final runner stores `active_and_drain_ns = active_ns + drain_ns`. The primary
descriptive throughput in operations per second must be

`1_000_000_000 * operations / active_and_drain_ns`.

Active-only timing is supplementary. Constructor and required support setup can
be added for a separately labelled lifecycle total; they must not be silently
folded into some variants but omitted from others.

The new build script rejects uncommitted relevant sources, invokes the exact
compiler with the declared release flags, and records the command, compiler,
Cargo.lock/source hashes, stdout/stderr, and binary hash. The runner rejects a
non-built manifest or mismatched HEAD, binary, or source hashes. Merely asking an
installed rustc for its version was not enough to bind a previously built
binary to that compiler command.

The build and screen must run at the same frozen HEAD. Committing only the build
evidence between them would still change HEAD and correctly trigger the current
gate; the root researcher has chosen to commit build/raw evidence after the
screen completes.

## 4. Eighteen mocked runner paths

The final runner was executed under `unittest.mock` with a temporary fake binary,
controlled build manifest, intercepted `subprocess.run`, fake process usage, and
a deterministic unshuffled job list. **No actual screen or timing child was
started.** Temporary test files were inspected and removed; the compact results
are retained below. The tests checked output JSONL, decoded sample sidecars,
manifest state, child-call count, and fsync-call count.

| Injected path | Mock child calls | Result rows | Sample rows | fsync calls | Observed result |
| --- | --- | --- | --- | --- | --- |
| Timeout with partial output | 1 | 1 | 0 | 1 | Failed row retained |
| Launch OSError | 1 | 1 | 0 | 1 | Failed row retained |
| Child exit 9 | 1 | 1 | 0 | 1 | Failed row retained |
| Malformed JSON | 1 | 1 | 0 | 1 | Failed row retained |
| Missing fields | 1 | 1 | 0 | 1 | Failed row retained |
| Wrong JSON top-level type | 1 | 1 | 0 | 1 | Failed row retained |
| Wrong request seed | 1 | 1 | 0 | 1 | Failed row retained |
| Reads+writes count mismatch | 1 | 1 | 0 | 1 | Failed row retained |
| Raw sample count mismatch | 1 | 1 | 0 | 1 | Failed row retained |
| Negative sample nanoseconds | 1 | 1 | 0 | 1 | Failed row retained |
| Second-backend checksum mismatch | 2 | 2 | 2 | 4 | Both rows/samples retained, failed manifest |
| Complete simulated one-round run | 76 | 76 | 76 | 152 | Complete manifest; inclusive denominator checked |
| Existing manifest | 0 | 0 new | 0 new | 0 | Rejected; original content unchanged |
| Existing sample sidecar | 0 | 0 new | 0 new | 0 | Rejected; original content unchanged |
| Build status not built | 0 | 0 | 0 | 0 | Rejected before launch |
| Build HEAD mismatch | 0 | 0 | 0 | 0 | Rejected before launch |
| Binary hash mismatch | 0 | 0 | 0 | 0 | Rejected before launch |
| Source changed after build | 0 | 0 | 0 | 0 | Rejected before launch |

Additional codec vectors covered an empty sample list, zero, the boundaries
127/128 and 16,383/16,384, a large index, and nanoseconds `2^64-1`. Every vector
round-tripped exactly; a deliberately corrupted checksum was rejected. All
successful mock sample records were decoded and compared with their original
pairs. These are process/error-path checks, not simulated physical storage
failure or power-loss guarantees.

## 5. Allocation, memory, and comparison interpretation

For the sequential code kernels, no operation allocates by source construction:
support lists and scalar vectors have fixed capacities; lazy append flushes
before exceeding its reservation; and group traversal does not build a temporary
collection. Sampling vectors and the sampling plan are also reserved before the
active loop. Post-timing JSON formatting does allocate. This is an invariant
audit, not an observed allocator-call count or a claim of zero whole-process
allocations.

The capacity accounting correctly includes the relevant vector buffers, nested
vector storage, and object sizes without counting the shared `Shape` object
twice inside a store. Eager/lazy require the shared supports at runtime;
pair/group do not. The common shape, trace, oracle, and sampling records are
harness costs, not all part of every store's owned memory. Allocator metadata,
rounding, and resident memory are not measured. Baseline capacity remains null.

The optional Nazo control is linked into the same Cargo build under Rust 1.100.0;
the root package's older `rust-version` field is a minimum requirement, not the
compiler selected for this build. `Store::with_shards(...,1)`, normal randomized
hashing, real locks, and scalar copy/XOR callbacks are used. That configuration
is explicitly a contextual generic-store path. It is not a fixed-array
mechanism, a default-configuration scaling result, or an equal-service
engine-versus-engine experiment. Valkey and Kevy are appropriately excluded
from this restricted-code ranking.

The declared data sets contain only 6, 20, or 70 words. They are small warmed
component cases, and the precomputed operation trace and instrumentation can
dominate their footprint and timing. No conclusion about large-index cache
misses, NUMA placement, native-value lifetime, TTL, deletion, durability, or
multicore scaling follows from them.

## 6. Limits that remain after the fixes

Active wall time includes trace iteration, the sampling branch/clock calls,
sample recording, black-box boundaries, and digest arithmetic. It is not a
measurement of isolated instructions or memory probes. Per-sample latency
includes clocking overhead and reflects an instrumented execution. The
nearest-rank quantile implementation is correct, but small read/write sample
counts do not establish a stable P99.9. Sample maximums are not the maximum of
all operations. No outlier removal is permitted.

Whole-child CPU usage includes preparation, warmup, oracle work, validation,
formatting, and output. It must not be divided by operation count and relabelled
as hot-loop CPU cost. The model's hint and log counts are not measured cache
misses or actual DRAM traffic. Lack of atomics in the sequential code kernels
does not remove synchronization obligations from a future engine; the baseline
wrapper's real locking path remains distinct.

Physical core/SMT exclusivity, NUMA control, and usable PMU access have not been
established. The binary has no formal benchmark mode and the output marks that
fact. This review therefore permits only the declared exploratory screen. It
does not clear the user-requested formal hardware or equivalent-engine gates,
and it does not replace external independent review before merging.

After delivering this review, the reviewer stops local tests and searches until
the root researcher reports that the timing run has ended.
