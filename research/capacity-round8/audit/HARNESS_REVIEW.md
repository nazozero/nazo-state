# Q8 harness: independent source review

Reviewer: `/root/experiment_review`. Root authored `bench/src/main.rs` and
`bench/src/metrics.rs`; this reviewer did not edit either file or run a benchmark.
The reviewer separately authored the capacity correctness tests. This review is
of charging boundaries, input/model correctness and measurement interpretation;
it does not certify performance or physical hardware isolation.

## Findings corrected before measurement

1. The first mixed trace used an odd affine permutation modulo a power of two
   and selected writes with `i % 2`. That permanently separated write keys from
   read keys and repeatedly wrote identical versions. The revised `mixed_key`
   rotates the permutation seed once per full epoch, and each epoch uses a new
   write version. The final-state model uses the revised mapping/version. Since
   the multiplier is odd, every epoch visits every key once; alternating the
   seed parity makes each key alternate between read and write over successive
   epochs. All formal capacity cases have four or eight complete peak epochs,
   and more at the trough. Each completed mixed phase is exactly 50:50.
2. The first histogram emitted P95/P99 even for a single maintenance event. The
   revised gates are P50 at two samples, P95 at 1,000, P99 at 10,000 and P99.9 at
   100,000. Low-count constructor/maintenance/handle-close events retain their
   sample count, exact bins and maximum but do not invent tail percentiles.

These changes were requested before any formal observations. They must not be
described as post-result selection or as new engine optimizations.

## Sources and values

`f7_store.rs` was compared byte-for-byte with
`ac8f72426d1563c524b933df5c50b9980f461033:src/store.rs`: exact match, 23,277 bytes,
SHA-256 `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9`.
Thus the F7 control includes the final P rejected-candidate Drop adoption; it is
not silently the older F7 measured-source version or main Baseline.

`Scalar` and `Inline([u8;4096])` have no Drop implementation and contain no
dropping fields. They exercise `needs_drop == false` without a Drop counter
changing that property. Boxed and Owned values exercise true; all four wrapper
types remain non-Clone. Complete payload checks are outside timed phases.

The byte adapter's agreed minimal representation is `Box<[u8]>` for both key
and value, applied to both F7 and Q8. Borrowed reads, whole-value replacement
and synchronous deletion do not need Vec spare capacity. Direct
`Box::<[u8]>::from(slice)` retains an arbitrary-length byte contract and performs
the required ownership copy inside the measured set. This is a caller type
choice shared by the controls, not a Q8 core-patch benefit. Formal inputs use
64-byte keys and either 64- or 4,096-byte values; they are not an all-key-length
claim. Kevy uses its public set/get_with/del paths. Its overwrite may retain an
existing key where Nazo's owned-key API constructs an incoming owner; that is
an actual public-API cost, not a reason to add an artificial copy to Kevy.

Report-stage correction: the following original “same FxHasher family” wording
was too broad. Fixed Kevy byte queries use `KevyHash::kevy_hash` with the
two-stream `hash_bytes_pipelined`, while Nazo uses std Hash with legacy
`FxHasher`. The source-bound correction is in
[HASH_CONTRACT_CORRECTION.md](HASH_CONTRACT_CORRECTION.md); the raw shorthand
label and measured bytes are preserved. This is a full public byte-path
comparison, not a same-hash-algorithm or table-only experiment.

Original wording retained for the review history: The same FxHasher family is a trusted-key comparison choice. Rust Hash for a
slice owner can supply length/discriminator input differently from Kevy's
internal hashing, so this does not imply identical hash outputs, probe groups
or shard occupancy. No production hasher default is changed.

## Model and complete path

The 3N-key model covers every original, churned, regrown and unused identity.
After state-changing phases the harness verifies every expected live payload
byte, every absent identity and the physical resident count. The pre-sweep
expiry check deliberately validates logical reads without claiming expired
residents are already gone; physical counts are checked after actual sweep.
Declared sparse-expiry counts use ceiling division consistently with the
multiple-of-denominator insertion/refill pattern.

The affine order is a deterministic full-set permutation, not a random,
Zipfian, hotspot or adversarial distribution. Full validations warm the working
set between measured phases; both controls receive the same logical schedule.
Results should be described as these phased, closed-loop workloads, not an
uninterrupted service lifetime or a fixed-arrival SLO.

Set includes payload generation, ownership allocation/copy, insertion and
retirement of an old owner. Remove completes synchronous owned destruction;
the byte contract does not require copying the removed value to the caller.
Read consumes a common header/tail checksum via a borrowed callback, and full
payload validation is separate. It does not measure a full payload read/copy.

The reported total is the sum of named operation phase wall/CPU values,
including Store construction, shrink/no-op maintenance, regrowth and final
per-key deletion. It excludes fixtures, validation, reporting, clock control
and final empty-handle close. This exact boundary is stated in output and PLAN.
The last exclusion matters: Kevy's close can detach empty-table teardown, so
that diagnostic cannot be ranked as synchronous whole-engine destruction.
Compare per-run total time/CPU; do not call `logical_ops/total` a fixed-business
TPS, because a shrink run counts one additional maintenance operation.

## Allocation and memory

The census feature compiles a System-delegating GlobalAlloc; the normal timing
build has no allocation counter branch or shared counter write on every
allocation. Before each phase, the latency sample buffer is allocated, the
requested-byte peak is reset and counters are sampled. After the action loop,
counters are sampled before memory-file reads, geometry JSON or histogram
serialization. Fixtures and primed stdout precede `base_live`; the current
sample-vector capacity is subtracted from the requested-live/peak comparison.
Temporary reporting allocations are outside phase deltas.

These are requested allocator-byte counters. Realloc's internal transient copy,
allocator usable size, page fragmentation and direct mmap are not measured by
them. `allocation_size()` is the native table geometry; `capacity()` is only the
tombstone-sensitive lower bound on insertion capacity. The native tuple-owner
size must not be mistaken for F7's actual retired Record element size.

Kevy's separately reported `mapped_bytes()` is 2MiB-rounded mapping reservation,
not resident memory: released pages can remain mapped after MADV_DONTNEED.
The Cargo lock selects one actual kevy-madvise 7.0.0 crate instance for this
observation. RSS/PSS include the process, fixtures and, in latency mode, the
sample buffer. Stage endpoints are not exact transient peaks. The inherited
VmHWM anomaly remains a reason not to treat that field as a validated monotonic
peak. Background close can overlap its diagnostic endpoint; no zero-retention
or synchronous-cleanup claim should be inferred from it.

## Time and adoption boundary

Batch throughput uses outer clocks; latency uses separate processes and exact
integer-nanosecond histograms. CPU from latency/census builds is instrumented
and must not be pooled with normal-throughput CPU. No clock subtraction is
performed. Whole maintenance has one observation per run and shard sweeps only
the configured shard count; the sample gates correctly prevent P99.9 claims.

The compact-versus-retain native comparison uses the same Q8 implementation,
varying only whether explicit maintenance is invoked. The sweep comparison
uses the exact F7 source and Q8 retirement delta. The byte F7/Q8 retain control
exposes any observed ordinary-path/code-layout regression instead of assuming
source-locality proves equal performance.

The completed Box-owner substitution was reread: both the actual Store type
and the timed key/value construction use Box slices, matching the emitted
record geometry. The source fingerprints and reviewed conditions are recorded
in `HARNESS_SOURCE_REVIEW.json`.

After the two corrections and complete Box-owner substitution, no further
source-level correctness or fairness blocker was identified. Formal evidence
still requires the separately maintained runner's source/ELF freeze, retained
failures, histogram/summary audit and the complete lifecycle decision. A local
memory or sweep gain is not complete-engine superiority over Kevy, Redis or
Valkey, and these memory-only tests do not change durability guarantees.
