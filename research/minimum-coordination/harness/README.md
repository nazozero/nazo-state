# Completed-work native harness

This round-seven harness compares six implementations in one optimized executable.
It changes the round-six *workload contract*: each worker must finish a fixed
number of operations with the same read/write mix. A faster writer cannot obtain
a better aggregate score by completing more writes while another reader starves.
Do not compare its absolute rates with the earlier timed 3R/4W campaigns.

```text
bench-coordination BACKEND OP PATTERN THREADS OPS_PER_THREAD READ_PERCENT BYTES PASS [KEYS]
```

- `BACKEND`: `baseline`, `stack`, `fair`, `mutex`, `inline`, or `parked`.
- `OP`: `point`, `pair`, or `churn`.
- `PATTERN`: `uniform` or `hot`. Churn requires `uniform` and uses a private key
  in a distinct shard for every worker.
- `THREADS`: 1–8; the process requires at least one additional allowed CPU for
  its coordinator. Affinity IDs come from `sched_getaffinity`, never guessed.
- `OPS_PER_THREAD`: a positive multiple of 100. Every worker completes all of it.
- `READ_PERCENT`: 0–100. Multiplication by 37 permutes the residues modulo 100;
  the thread offset changes their phase. Every 100 operations have exactly the
  requested mix. Percentages 100 and 0 are pure read and pure write controls.
- `BYTES`: nonzero power of two, normally 64 or 4096.
- `PASS`: `throughput` or `latency`. Throughput does not read a clock or update
  a diagnostic atomic for each operation. Latency records every operation.
- `KEYS`: power of two, at least 16, default 1024. All backends have 16 shards.

Example admission command, **not a formal comparative result**:

```sh
target/release/bench-coordination baseline point uniform 4 1000 90 64 throughput
```

## Exactly matched operations

The workload uses non-Clone values with a `Vec<u8>`, `String`, and version. Every
replacement allocates both native buffers and physically fills the entire byte
payload with nonzero data. Reads access and check a changing byte position and
a String byte. The callback reads the preceding version and publishes version
plus one exactly once. No shared counter is added to timed native operations.

Each pair is permanently formed from two distinct shards. A pair read calls the
same exclusive `transaction` API as a pair write, returning two `Keep` changes.
Readers check equal versions while holding that transaction; two independent
point reads would not implement this contract. Uniform pairs form a disjoint
partition, so all versions and byte contents can be validated per key afterward.

Churn is deliberately a private-key lifecycle control: remove returns the old
native value synchronously; the worker accesses it, inserts the new value into
the absent key, checks the insert result, and drops the old value. There is no
concurrent observer during its legal absent interval. This is one **cycle**,
containing remove and insert, per reported write operation. It must not be
presented as a single map call or a shared-key churn scalability result.

Every worker does 100 read-only warmup calls before the common start. Expected
versions are computed outside the timed phase from the deterministic trace, not
from measured write counters. After every worker joins, every key's exact
version, every payload byte, length and complete String are checked. The
whole backend is then dropped synchronously. Drop-count and allocation-count
verification belongs to the separate diagnostic; it is not mixed into timing.

The dispatcher, key selection, branch selection, checksum, validation assertions
on accessed bytes, and user callback are common workload costs. Report complete
workload rates; they are not isolated lock-instruction latency or an intrinsic
algorithmic lower bound. `uniform` uses the index
`(104729 * op + floor(op / 100) + 17 * thread) mod key_count` (or pair count).
For each fixed position in the 100-operation mix, successive blocks advance
by the odd number 10472901; every key/pair is therefore covered over a complete
power-of-two-length block cycle. This avoids limiting a 99:1 worker's writes
to one quarter of the key set. It remains a deterministic coverage trace,
not an independent random arrival process, business trace or Zipf distribution.
Its arithmetic is charged equally to all controls.

## Timing, CPU and memory boundaries

Key construction and expected-version oracle replay occur **before** every
engine lifecycle clock. `setup_ns` starts immediately before constructing the
backend and includes inserting all initial native objects. `prepare_ns`
includes thread start, read-only warmup, barriers and the ready memory observation.

`phase_ns` starts at one coordinator epoch just before opening the start barrier
and ends after **all** workers join. It includes scheduling delay, contention,
all completed callbacks, their allocations and synchronous retirement, and the
slowest worker's tail. Worker `start_lag_ns` and `finish_ns` use that same epoch;
their thread CPU time covers the operation loop. Worker count is fixed and each
has exactly `operations_per_thread` completions. The range of per-worker finish
times can reveal unequal progress even when all workers eventually complete.

`phase_cpu_ns` is whole-process CPU between that epoch and all joins. The
`lifecycle_ns` / `lifecycle_cpu_ns` endpoints additionally include every-key
validation and final backend Drop. Validation and Drop also have separate wall
times. Initial setup and warmup are separately reported and are not included in
the lifecycle endpoint named here.

`full_lifecycle_ns` / `full_lifecycle_cpu_ns` additionally include backend
construction, all initialization, participant registration, thread preparation,
warmup and the ready smaps diagnostic, ending at the same final backend Drop.
They exclude key/expected-oracle preparation, the before/after-Drop smaps calls,
and histogram/JSON reduction. Thus the complete-engine cumulative fields
charge setup and warmup without charging the O(measured operations) oracle to
the engine. They are harness-observed cumulative cost, including thread startup
and the disclosed ready memory diagnostic, not isolated library CPU.

The parent's subprocess resource measurement can additionally report CPU for
the *entire process*, including expected-trace generation and output reduction.
Do not interchange these CPU definitions.

RSS/PSS are `/proc/self/smaps_rollup` snapshots before setup, with workers ready,
and just after backend Drop. They are not peaks or isolated engine allocation
counts. Ready and after-Drop snapshots include worker stacks, the key/expected
vectors, allocator retention and, in the latency pass, preallocated or filled
sample vectors. They precede histogram/JSON construction. Compare memory using
the same pass and configuration; native lifetime correctness does not imply
RSS must return to its starting value.

The latency distributions measure complete `perform` calls, including common
dispatch/selection cost and the synchronous API return. Samples are sorted only
after the lifecycle timing and memory endpoints. An exact run-length histogram
`[[nanoseconds,count],...]` retains every sample, allowing independent quantile
reconstruction without storing per-operation traces. Quantile rank is
`floor((n-1)*p)`, with 0-based rank; absent samples produce null quantiles. Keep
read and write distributions separate. A P99.9 from a small number of samples
does not become reliable merely because the rank calculation is exact.

These are closed-loop fixed-work measurements on the observed machine. Faster
workers leave after their required batch, reducing contention for workers that
finish later. This is a finite-batch makespan, not steady-state fixed-concurrency
service latency. They are not open-loop service response tails, and no physical CPU isolation,
coherence traffic, PMU or scheduler guarantee is inferred.

## Build and admission

Build with the exact Rust 1.100.0 toolchain, Edition 2024, offline dependency
cache and the checked Cargo.lock. `cargo fmt --check`, `cargo check` and strict
all-target Clippy apply to this harness. Formal execution requires a separate
frozen experiment matrix, source/ELF receipts and independent source review.
Keep every admitted run, including timeouts, failures and regressions.

Source inspection must confirm that the measured ELF retains actual native
allocation, nonzero initialization, payload checks and destruction. The six
backend adapters use the same native type, hash, trace, payload construction,
validation and timing endpoints. The new control modules are reviewed in their
own crate, with their exact algorithmic differences recorded separately.
