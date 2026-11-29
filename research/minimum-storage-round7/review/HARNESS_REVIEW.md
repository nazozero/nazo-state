# Independent harness review

Reviewer: `audit_round6`, separate from the harness and control authors.
This is source inspection only; this reviewer ran no compilation, test or
timing process. Source paths are relative to `research/minimum-storage-round7`.
The prior-evidence/cost analysis is in `PRIOR_AND_COST_AUDIT.md`.

## Review status before campaign freeze

Read `harness/src/lib.rs`, `harness/src/bin/mapbench.rs`,
`harness/src/bin/enginebench.rs`, `controls/src/lib.rs` and tests, and the
Baseline ablation's generator, patch and tests. The root `src/store.rs`,
Cargo.toml and Cargo.lock were unchanged when inspected. No native ownership
or exact-key semantic blocker was found in the inspected adapter paths.

The following findings were sent to the parent before measurement:

1. **Exact recompute configuration:** the harness uses
   `Cached<false,true>`. The control tests initially omitted that combination;
   source now includes it in differential, full-collision/lifecycle and layout
   tests. A fresh test gate remains the control author's responsibility.
2. **Batch versus tail/shard metadata:** source now includes `sampling` and
   `shards` in every Context batch row. Tail-instrumented batch elapsed/CPU must
   never be pooled with uninstrumented throughput rows.
3. **Runtime modulo in hot loops:** the first version selects queries using
   `i % n`, which can add a division in each short read/hash operation. The
   revised source uses cyclic iterators for map reads/hashing, PreparedRead
   reuse and engine query/transaction streams. Expected-value calculations
   retain modulo outside the timed interval. The fixed periodic write decision
   remains part of the declared mixed-operation trace. This finding is closed
   at source level; no generated-code instruction count is inferred.
4. **Reserve after churn:** a dense churn could already have grown the table,
   making the original `reserve(n)` a no-op. Revised code requests current
   `capacity() + 1` additional elements and records that request with the prior
   logical capacity and table allocation. This exceeds the current remaining
   growth budget and forces reserve work even after churn. It need not mean
   the same physical growth factor across histories. This finding is closed;
   retain the measured before/after geometry rather than assuming it.

## Matched control interpretation

`filtered` versus `recompute` is the clean same-layout resident-rehash pair:
both store and read the hash for exact candidate filtering, and only the
rehash callback uses the cached field versus recomputing from Key.
`cached` versus `filtered` is the clean existing-field prefilter pair.
Lean versus cached records is a net representation comparison, including
field positions/stride and rehash/filter choices where applicable; it is not
an isolated eight-byte or one-instruction estimate. The unused
`Cached<false,false>` is not a necessary timed control: an unobserved cached
field could allow stores to be optimized away. No artificial observer should
be added to production-shaped operations merely to prevent that optimization.

All variants compute a fresh incoming/query hash, preserve complete Eq after
any filter and use the same explicit seeded builder for a matched run. The
direct mature HashMap and HashTable controls remain independent strong
implementations. The LazyCached entry boundary test is an exact mechanism
check; its existence alone establishes neither a timing win nor an engine
rewrite recommendation.

`Sip` is `BuildHasherDefault<DefaultHasher>`: deterministic DefaultHasher for
this pinned Rust toolchain. It is not the randomly seeded `RandomState`
configuration of a default production Store. `Fold` is
`foldhash::fast::FixedState` with the run seed. These names and seed choices
must remain visible; measurements do not establish an unqualified collision-
resistance recommendation.

## Baseline ablation scope

`baseline-filter/build.rs` copies the frozen root Store implementation and
adds a full-hash guard to exactly six existing predicates: PreparedRead,
remove, mutate, transaction read, transaction delete and transaction put.
The specified replacements/count assertions and `baseline-filter.patch`
agree. Record shape, allocation, hash calculations, locks, clocks, callback
order, publication and retirement are unchanged. The generated source and
root source must be included in the campaign bindings; substring counts alone
would not detect unrelated changes in a future upstream file.

The wrapper is an in-memory Store ablation. It does not instantiate the durable
wrapper. enginebench invokes the actual Store API with its synchronization and
TTL semantics, but runs one thread. It is not evidence about multicore
contention, external Redis/Valkey/Kevy comparisons or durable commits. A raw
map or this API result can support a scoped handoff to F, not a completed
whole-engine superiority claim.

## Native ownership, allocation and exact checks

Keys are generated injectively from id through the reversible mix; long-key
variants differ either in their first or last eight bytes. Hit and miss
universes are disjoint. Payloads have no Clone implementation. Owned contains
a real 64-byte Vec; Large contains a 256-byte inline object; Box<Large> is an
explicit layout/indirection comparison. Moving these values does not clone
their owned buffers.

mapbench construction includes Key/Value creation and table allocation.
Ordinary query fixtures are prepared outside the interval. Replacement uses
preconstructed caller keys but constructs and destroys payloads inside;
fresh-key churn prepares caller keys outside but includes payload construction,
container growth and retired Key/Value destruction. Churn is one delete plus
one new-key insertion per counted unit. The first cycle replaces the complete
live identity set; it is not merely removing and reinserting the same keys.
Deletion and destruction phases charge their actual native destructors.
Natural construction and natural destruction are separately timed, following
earlier allocator activity; they are not a cold-process allocation test.

enginebench's mixed writes, two-key transactions and churn create caller
Keys/Values inside the operation interval. Its reads borrow prebuilt query
keys. PreparedRead total includes the handle vector's construction, hashing,
routing and destruction in addition to the requested reads. It does not claim
free preparation. The TTL fixture has a far-future deadline followed by an
already-past deadline for one eighth of the keys; full-state verification
checks live and expired semantics before and after sweep.

Read checksums consume observed payload content. Expected sums come from the
declared id trace, and exact final id/full-buffer validation checks resident
sets after major transitions. Build sums by themselves are generated from
expected ids, but are followed by actual table validation. Misses assert None,
not just a zero checksum. Separate control tests check native ownership/drop
counts, exact collisions and nontrivial replacement values. Timed mixed
updates intentionally replace a value with identical logical content; their
post-state alone would not detect an implementation that failed to mutate, so
the separate distinct-value correctness tests remain necessary.

The timed read streams are independent queries, permitting memory-level
parallelism. They are not result-dependent lookup chains. Mixed95/mixed50 use
a periodic write decision; at even table sizes it targets a periodic subset
of the permutation. Describe this deterministic access pattern rather than
calling it independently random read/write choice.

## Clocks, tails and memory

`measure` reports wall time with Instant and CPU time with Linux
`CLOCK_PROCESS_CPUTIME_ID`. It includes common loop/checksum work; process CPU
does not measure hardware cycles or PMU events. The CPU interval also includes
timer call overhead, material for tiny events but negligible only when the
measured event is sufficiently long. Preserve small-event raw timings instead
of subtracting an invented constant.

Tail mode separately records every measured native operation using Instant.
The timed interval encloses the operation and black-box barriers, not histogram
insertion or sorting. The surrounding aggregate interval does include per-op
clocks and sample insertion. The exact integer-nanosecond frequency histogram
allows independently reconstructing nearest-rank P50/P95/P99/P99.9 and max
without retaining a large per-operation trace. Keep each phase's real unit:
ordinary operation, two-key transaction, or delete/insert pair. Its clock
control measures that instrumentation's empty-path scale; percentile
subtraction is not justified. These are instrumented single-thread native-call
tails in a shared guest, not queueing/network/service latency or uninstrumented
nanosecond ground truth.

RSS/PSS come from `/proc/self/smaps_rollup` outside the elapsed/CPU interval.
They are instantaneous process snapshots, not peaks, table-only allocations
or memory reclaimed by a specific operation. Query vectors, code, allocator
metadata and retained pages are included. Even a row with `table_bytes=0`
after destruction can have retained query fixtures and allocator pages.
`table_bytes` is hashbrown requested table storage; nested Key/Value heaps are
excluded, and logical capacity can change through tombstones without a physical
allocation change. Use these two classes of measurement separately.

## Economical measurement scope

A useful primary matrix uses one fast hasher, u64 and long-prefix keys, and
two occupancies sharing the physical bucket count for direct, lean, cached,
filtered and recompute. Add only targeted boundaries: early-different long
keys for filtering, DefaultHasher for rehash/filter sensitivity, and inline
versus boxed larger values for movement cost. Compare the actual Baseline
against its six-predicate ablation on representative short and long keys.
Choose tail cases separately and retain balanced process order. The exact
run plan is the parent's campaign artifact; this suggestion does not require
the full Cartesian product of every available type and mode.

No measurement result is accepted by this pre-freeze source review. The four
source findings above are resolved. Compilation/test outcomes, exact final
source/binary bindings and campaign evidence remain separate checks.

## Independent census source follow-up

Read `census/src/count.rs`, `census/src/main.rs`, README and plan without
running the executable. The wrapper forwards valid allocations, deallocations
and reallocations to System. Successful realloc releases the old requested
size and accounts for the new requested size; a failed realloc leaves the
original live count unchanged. Its peak counts observed requested-byte states,
not the allocator's transient internal coexistence during realloc.

The intended counting interval is internally consistent: query objects,
argument Strings and the preallocated Row vector exist before `begin`; they
remain alive until `finish` turns tracking off. Map construction and all
resident Key/Value allocation, replacements, extraction, table changes and
destruction occur while tracking is enabled. Captures do not grow the Row
buffer. The final map drop happens before the final snapshot, and JSON/stdout
work occurs after `end`. Thus no deliberately untracked input buffer is freed
inside the tracked interval, avoiding an accounting underflow. This relies on
the single-threaded fixture, not a generic process-wide allocator monitor.

`requested_live_bytes == 0` at destruction is a balance of requested sizes in
that interval. It does not mean RSS/PSS is zero, allocator pages were returned
to the OS or an unrelated library has no allocation. Balanced created/Drop
counts support native lifecycle validation alongside safe ownership and
exact-id checks; aggregate equality alone is not a per-identity lifetime
proof. The final Hash/finish equality similarly checks this fixture's wrapper
use rather than all imaginable user Hash implementations.

The transparent Key wrapper adds no resident field. Supported numeric/byte
hash paths forward to the matching inner hasher method. The supplied unit
check compares plain and counted foldhash outputs; its test result is the
census author's gate. Eq counts are full-key callback entries, not compared
bytes or hardware memory accesses. Full-collision mode deliberately replaces
the final hash with zero while preserving exact Key comparison.

The first inspected census used Box-backed byte keys and Owned64 while timing
used Vec. This layout finding was corrected before the campaign. Independent
re-reading confirms census now uses the same mixed u64 key, Vec byte-key
size/content and Vec-owning 32-byte Owned64 representation/content as timing.
The updated census main source SHA-256 is
`dbcba030f1ead5ec69a03e7cd1ebf77f7ee3d75f08b1223c35f1ed63d9ddc438`.

The census remains a **separate fixture**, not a reproduction of the shuffled
timing trace: insertion/operation order and lifecycle sequence differ. Its
inline256 and timing inline256 have equal size/alignment but different checked
content. Accordingly, its allocation/Hash/Eq counts establish scoped mechanisms
and ownership balances, not the timing trace's exact per-phase counts, peaks,
RSS/PSS or cache behavior. This remaining boundary is now explicit in the census
README; matching object layout does not make different operation traces equal.

### Follow-up source snapshot

These are the bytes read for the resolved-source and census follow-up above,
not a statement that a later campaign binary was built from them:

| File | SHA-256 |
|---|---|
| `harness/src/lib.rs` | `3613dd7f95c0235c16389c0ad640a4e2f2f2f9be6816fa61125e6864f12c3a0d` |
| `harness/src/bin/mapbench.rs` | `276b7be2a00f6b70eff7605c5cda295e37ac6e45925ab0b89cbe6cda514f7788` |
| `harness/src/bin/enginebench.rs` | `daa9264b1746bd26342958b7854fb9678daa7d70bb7b1dc10d6420b14a351326` |
| `controls/src/lib.rs` | `63da94336d35928fdf46a6deb0b0908d5a69fe14c8b7056a5071ff8f4111cb74` |
| `controls/src/tests.rs` | `1aa95ba529aec7897581892dde44fe40fc01ab2c0a95c2683370c8fcb9fd3344` |
| `baseline-filter/build.rs` | `67d72a3dad610def8d8f9c1e19cd4ca043cbc99a14b094436f73c5e6ea11f157` |
| `census/src/count.rs` | `71015dbb4b9eb9da433b37c1c5c38aab7250cb6c38d86445173a422ea3c95fce` |
| `census/src/main.rs` | `96c8a6cb6d73450cd10f80b48455e944081023a9acf2c67c605a3af99d256316` |

## Completed C1 evidence audit

After the parent confirmed all timing processes had completed, this reviewer
executed the separately implemented `review/audit_results.py` against
`results/c1-storage-and-engine`, using the actual executables in
`/tmp/nazo-q7-target/release`. It **passed on its first execution**. No auditor
correction, raw result change, rerun or discarded observation was needed.
The machine-readable result is `review/C1_INDEPENDENT_AUDIT.json`.

| Independently checked item | Result |
|---|---:|
| Declared jobs / completed fresh processes | 29 / 403 |
| Original stdout/stderr streams | 806, all hashes correct; stderr empty |
| Raw rows / independently recomputed summary cells | 6,316 / 1,264 |
| Exact histogram bins / individual samples | 195,247 / 32,505,856 |
| Hash-only result comparisons across matched controls | 194 |
| Same-layout per-phase geometry comparisons | 1,512 |
| Measured source files checked against Git and worktree | 36 |

Every planned mode/round occurred exactly once at the declared cyclic position
and seed. The independent model re-created the mix function and Fisher-Yates
trace, including non-power-of-two partial cycles, to check all expected
payload checksums, operation units and resident counts. Hash-only sums were
checked across controls rather than by reimplementing foldhash. Every tail
histogram's count and nearest-rank P50/P95/P99/P99.9/max matched. All summary
median, min, max and complete-round arrays matched independent aggregation.

Native record sizes, physical bucket counts inferred from actual table
allocation, hit-only growth at full capacity, post-churn reserve requests and
shrink transformations matched the pinned hashbrown rules. Recompute/filtered
and cached/filtered matched exact logical capacities and requested table bytes
in every applicable phase/round; tombstone capacity reductions were allowed
without inventing a physical allocation change.

The measured source binding remains
`d8d6a885664d5447c167e8bba61d02aa0d710bfa`, whose locally verified Git tree is
`6aeb2e3571dfea22f5c47644bb9f7c50caebcc9b`. The audit does not rewrite that
historical source identity when research is transported to another commit.

| Artifact | Verified SHA-256 |
|---|---|
| `raw.tar.gz` | `9868000b8e88669be9d193ae6c4562da20c5b1509c792173103e542ccffe74cd` |
| Initial pretty-printed `summary.json` | `21ab5867687d9b4da77433c5f0ce9dfc8fc356e3c71b2dc718d2be54677bc3be` |
| Final whitespace-compacted `summary.json` | `b6b59cb22b270ae3070caa6ea62cbb9937756639a057c2ed05063aaf766b8da7` |
| Actual `mapbench` ELF | `254199c83f39cef20d132d408c0cf058a4e691421b0ba89560c1bfe6c9001257` |
| Actual `enginebench` ELF | `cec938adf4c78620f03fe6b671bfc2762f4a99b3f31474089971f6ea4f43106f` |

The parent subsequently removed JSON whitespace only and reran the same audit
successfully. The final `C1_INDEPENDENT_AUDIT.json` binds the compacted bytes
above. The raw archive, data values, round ordering, original source identity
and actual ELF bindings were unchanged; this was not a measurement rerun.

This accepts artifact consistency, semantic trace checks and numerical
aggregation for the exploratory campaign. It does not convert a shared guest
into exclusive hardware, process snapshots into isolated table memory, or
single-thread instrumented native calls into service tails. No global
Kevy/Redis/Valkey superiority or durable-engine result follows from this audit.

### Numerical interpretation cross-check

The complete-round data also limits the adoption claim. A ratio of two
separately calculated medians need not agree with the median of matched-round
ratios. Each matched round shares its seed/trace, so examine both and retain
every round rather than choosing whichever aggregate is favorable.

For example, in `engine-sip-bytes64-owned64-n65536-batch`, mixed50 has separate
Baseline/filter medians of 216.781/150.198 ns, suggesting a 30.7% reduction.
However filter is faster in only one of six matched rounds, and the median
filter/Baseline round ratio is **1.0278**. In the same job, tx2's separate
medians are 418.607/267.549 ns, but only two of six round pairs favor filter and
the paired-ratio median is **1.0073**. These are properties of the retained
observations, not evidence of a reproducible 30-36% algorithmic gain.

Scoped favorable signals exist: fold bytes256 and bytes1024 misses at n=65,536
favor filter in all six matched rounds, with paired-ratio medians of 0.9323
and 0.9151. Conversely, dense fold bytes256 tx2 at n=111,411 favors filter in
only one of six rounds (paired-ratio median 1.2912), and fold u64 mixed50's
instrumented P99.9 is higher with filter in all four tail rounds (paired-ratio
median 1.0659). These selected examples are checks on interpretation, not a
replacement for the full matrix or a formal statistical significance claim.
They do not support unconditional adoption of all six predicates.
