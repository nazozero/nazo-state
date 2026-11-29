# R2 targeted measurement source contract

All measurements here use the new dense feedback interface. They do not
rerun or repair the old cyclic-convolution experiment. The accepted Rust
source is R1a `afa5eb5c6d33b8d6382176f68533e502c94b818b`; all ten new tests,
6,432 finite model configurations, formatting and strict Clippy passed.
`evidence/checks.json` binds the binary and all program sources. The first
R1 driver startup failure is retained separately and executed no tests.

The source-frozen runner `scripts/run_matrix.py` executes:

- 40 configurations times five deterministic randomized-order repetitions:
  **200 throughput rows**. Seeds: 11, 23, 37, 51, 79.
- 12 selected configurations times three separate repetitions:
  **36 latency rows**, each with 65,536 samples. Only aggregate P50/P95/P99/
  P99.9/maximum are retained; no large raw sample vector is committed.
- Per-command timeout: 60 seconds. Serial execution; no concurrent benchmark
  is launched. Every row, including unfavorable results, is retained.

Grid shapes `(rows,columns,replicas,point selection probability percent)`:

```
(32,16,1,20), (32,256,1,20), (32,1024,1,20), (32,1024,1,100),
(32,1024,2,20), (32,256,1,95), (1,1,1,20)
```

Each uses direct materialization with cached columns, ordinary eager row
tags, scanning row tags, and the factored representation. The singleton and
pure-point cases expose overhead; even replicas remove the feedback term
for both eager and factored implementations. The percentage is a trace
selection probability, not a claim of an exact realized ratio.

Full-coimage sizes are 256, 4,096 and 65,536 with point selection probability
20%, plus 4,096 with 100%. The variants are direct, eager derivative
materialization, and ordinary global lazy. Global lazy is the constructive
witness itself; no faster/newly named version is fabricated.

Throughput has 16,384 operations, or 4,096 when logical size is at least
65,536. A grid unit includes one mutation (sometimes a simultaneous two-row
feedback batch), one raw read and one column read. A coimage unit includes
one mutation and one raw read. Different families are never pooled into
one ns/op statistic. There are up to 1,024 separate warmup operations before
each timed pass.

Every binary invocation constructs an expected direct result outside the
timed interval, checks every returned value through the digest, then checks
all final raw values (and all grid columns). The full direct state, trace,
and latency sample buffer remain allocated. Retained candidate vector
capacities and struct bytes are not RSS, PSS or total process memory. Setup
times begin after input creation, and destruction is excluded. These are
operation-path measurements, not complete lifecycle accounting.

The runner verifies the fixed compiled binary against successful gates,
checks code/source hashes before and after, and records verified inherited
logical CPU affinity. Physical CPU exclusivity/topology is not established.
An actual `perf_event_open` cycles probe is attempted once and retained with
its returned errno. No CPU cycles, cache misses, coherence traffic or
allocator counts are inferred from wall time. Latency includes clock-call
overhead; no guessed correction is subtracted. All timing is exploratory.

The exact plan, environment, runner/code hashes and errors go in
`evidence/matrix.provenance.json`; every aggregate goes in
`evidence/matrix.jsonl`. The runner refuses to replace an existing matrix.
The necessary next question is whether eliminating column-vector maintenance
changes real operation costs in the declared nonzero-feedback family, and
whether that advantage disappears or reverses on the zero-feedback and
pure-point controls.
