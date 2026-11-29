# Independent source review of the frozen #19 arithmetic checker

Reviewer: mathematical-source audit child, independently of the checker author.
Date: 2026-11-29 UTC. No original binary or benchmark was executed. No author
checker was imported. This is a source-level review of the root's arithmetic
reconstruction and the frozen producer, not a second measurement run.

## Inputs and identity

| File | SHA-256 inspected |
|---|---|
| `complexity/verify_screen.py` | `79bf1c832bf767e31de2e4f9bfef5f17c213064a84575d94473ec1b87b863377` |
| frozen `prototype/src/bin/screen.rs` | `934a8567e6e5b4a676b08389f008ebed57471242f22f0a01dc133a1400576889` |
| frozen `scripts/run_screen.py` | `771739b006cb71c5650af7bf71df4c4cba8ff7b006122a204c2ae862c1712a50` |
| frozen `prototype/src/lib.rs` | `2617ba921bd372772cb0993c4bd028f57e35dff53e9ed949f3970755e4148b6c` |

Frozen checkpoint: `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120`. The producer's
build record identifies Rust 1.100.0, commit
`0ef1bc386059596dada8fb65b50425aab2ea637a`, x86_64 Linux. The evidence's
earlier build/source commit `3f6ebc0462f7226d4aa4c60ae2fca5e7c7d98e3b`
need not equal the later evidence checkpoint; the checker verifies the
recorded source-file fingerprints instead of silently substituting HEAD.

## Arithmetic correspondence

No mismatch was found in the reviewed computations:

- **Trace generation:** the three xorshift operations have the same order.
  Python masks after the left shifts reproduce Rust `u64` truncation; the
  intermediate right-shift XOR cannot introduce bits above bit 63. Slot
  choice, threshold comparison, initial words, and the 21-bit rotation agree.
  This validates the declared deterministic trace, not an unbiased random
  workload model.
- **Digest:** multiplication and addition are reduced modulo `2^64`, and the
  rotation uses the slot index. The Python helper also handles rotation zero.
  Read and final reference digests have the same accumulation order.
- **Sampling:** SplitMix uses a separate state initialized by the same XOR
  constant, wraps at the same operations, and selects one offset in each
  32-operation block. For the frozen operation count this is 4,096 samples
  per row. The job matrix, shuffle seed, per-job seed and variant order agree
  with the producer.
- **Quantiles:** Rust's `ceil(n*p/d)-1` equals Python's `(n*p-1)//d` for
  positive integers. Empty groups give nulls in both. Read/write partitioning
  is derived from independently regenerated operations, not trusted labels.
- **Packing:** independent base64/zlib/unsigned-varint decoding checks the
  decompressed checksum, count, increasing indices, canonical integer form,
  and 64-bit bound. It does not call the producer's decoder.
- **Lazy maintenance:** the producer flushes an already-full buffer before
  appending the next write. The checker follows that order, counts every
  pending entry examined on reads, and counts sampled flushes at the triggering
  write's index. Final drain applies the remaining deltas; charging every
  write by `F=sum_{i=0}^d binom(k,i)` counts its hint work once, including drain.
- **Support sizes:** `H=sum binom(2k,i)`, update support `F`, and raw-query
  support `sum_{j>d, binom(j-1,d) odd} binom(k,j)^2` agree with the explicit
  subset masks. The support-capacity check is intentionally a lower bound,
  since `Vec` capacities can exceed lengths.
- **Capacity formulas:** the fixed constants match the recorded 64-bit
  layouts: `Shape` 128 bytes, `Eager` 56, `Lazy` 88, and the six-group control
  768 including its owned vector capacities. These are target-specific
  component accounting, excluding allocator overhead; Nazo-owned bytes remain
  unknown rather than invented.

## What the validation does and does not establish

The original Rust program checks every final candidate slot against the
reference vector. However, its printed `final_digest` is computed from the
reference vector **after** those assertions; it is not a separately emitted
digest of candidate memory. The independent checker reconstructs the reference
and verifies transcript consistency. It cannot, from that digest alone,
establish that a given external binary ran its assertions. Similarly, a
64-bit read digest is not collision-free evidence of every individual return.
The existing `all_final_slots_checked` field describes the original driver
and successful exit, not a newly replayed observation by this audit.

The checker appropriately reports `original_binary_replayed=false` and
`original_benchmark_reexecuted=false`. Hash consistency binds the retained
artifacts to their declared source. It does not independently authenticate
the clock, prove absence of host interference, or rebuild the original binary.

## Timing boundaries

`active_ns` covers the whole timed loop: trace traversal, sampling branches,
clock calls, sample-vector insertion and the read digest, as well as store
operations. An individual sampled operation is bracketed only around
`execute`; pushing the sample and accumulating the digest happen afterwards.
Therefore a quantile is neither the distribution of complete loop iterations
nor an end-to-end request latency.

Constructor timing includes `initial.clone()` and construction. Drain timing
includes the explicit deferred-maintenance drain. Initial validation,
reference-trace generation, warmup, final validation, formatting and printing
are outside active/drain. Destruction of the store and shared shape happens
later and has no separate timer. Thus constructor + required shape setup +
active + drain is not a complete isolated lifecycle measurement.

The Python `child_wall_ns` surrounds process launch and completion and also
includes a little parent bookkeeping. It covers the original oracle, warmup,
validation, output and destruction in addition to useful store work. It is
useful as a whole-process observation, but cannot be relabeled as pure engine
cost or used to extract teardown time by simple subtraction.

The empirical p99/p999 values are order statistics of the retained stratified
sample. A 95%-read job has many fewer sampled writes than 4,096, so its write
p999 may be its maximum. No confidence interval or population tail guarantee
is established. Three repetitions and shuffled execution order do not repair
the lack of exclusive hardware/PMU measurements. These limits do not invalidate
the finite mathematical code or its exploratory component evidence.

## Decision

The reviewed checker is suitable for its declared arithmetic-consistency
audit of frozen unfinished #19 evidence. No correction was necessary for the
reviewed seed, rotation, digest, quantile, flush, support or capacity formulas.
Retain the scope language above when reporting its eventual successful run.
Do not promote this result to a completed #19 conclusion or a general engine
performance result.
