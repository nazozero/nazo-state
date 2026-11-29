# Q8: capacity evolution and necessary retirement work

**Final delivery: only the24-line explicit capacity API.** The one-line
retirement candidate is removed from current production source and retained
as a research patch. Measured source remains77c844da; rebuilding the final
head produces different API-only source and must not inherit those numbers.
See [Report](REPORT.zh_CN.md), [F handoff](HANDOFF_TO_F.md), and [source identity](audit/DELIVERY_SOURCE.json).

**Collection stopped at253/342 observations:** complete190 throughput,
partial63/114 latency, zero0/38 formal census. Both original manifests retain
their literal running state and missing normal finalization. The unchanged
full gate rejects this archive; the separate partial gate checks its retained
bytes and completed throughput subset. No new collection or recovery copy is
being started, and this plan must not be continued again. An unavailable tool
session does not prove absence of a waiting controller in another PID namespace.
Under shared source visibility, no rollback and the frozen invocation, any old
waiter must check the now-changed source identity after acquiring the lock and
reject before spawning another child. See
[control visibility review](audit/CONTROL_VISIBILITY_REVIEW.md),
[interruption review](audit/SECOND_INTERRUPTION_REVIEW.md) and
[sealed evidence](results/interrupted-c1).


Continuation of [#34](https://github.com/nazozero/nazo-state/issues/34), based on
F7 `ac8f72426d1563c524b933df5c50b9980f461033`. Q7's completed package remains fixed
at `934fb464bcb800d6c4445d6ec83d191ff4fdcc5e`; P7 is
`8250e7456092ccb880f4ef38478255d44b47d9f5`. Those campaigns are not repeated.
The reference `f7_store.rs` is byte-for-byte F7's final Store implementation,
including its post-measurement rejected-candidate Drop correction.

Two concrete hypotheses are tested, without changing the table, ordinary
access path, cached resident hash, or absent-only insertion:

1. Expiration need not allocate a retirement vector or move owners that have no
   destructor. Owners that do need Drop still retire outside the shard lock,
   synchronously and in Key-then-Value order. Retirement needs no hash/deadline.
2. A caller can explicitly release historical table capacity after a sustained
   reduction in entries. Existing `HashTable::shrink_to_fit` and cached hashes
   suffice. No automatic policy, new field, or per-operation bookkeeping is added.
   Shrink costs and subsequent growth costs must both be measured.

The native panel uses non-Clone plain scalar/4096-byte inline values and real
owned Box/Vec values. The separate byte panel matches copied variable-length
input, borrowed output and synchronous per-key deletion with Kevy Embedded
7.0.0. Nazo's byte adapter uses owned `Box<[u8]>` keys and values: this contract
needs variable lengths but no spare Vec capacity. This is the same caller-side
choice for F7 and Q8, not a claimed effect of the engine patch. Both use
trusted-key nonrandom fast hashing supplied by kevy-hash, but not the same
algorithm: Nazo uses std Hash with legacy FxHasher; Kevy's byte queries and
routing use KevyHash with hash_bytes_pipelined. Nazo-State's production
RandomState default is unchanged. Algorithm, input encoding, routing and
representation remain each implementation's complete path. The frozen raw
hash label is an overbroad shorthand; see the source-bound correction in
`audit/HASH_CONTRACT_CORRECTION.md`. Do not attribute a product ratio solely
to its table or cached hash.

`PLAN.json` defines the finite campaign; `run.py` runs fresh processes serially
under the existing shared timing lock. `build.py` binds source-before/after,
Rust 1.100.0, dependencies and separate normal/census ELF files. No allocation
counters run in the ordinary timing executable. Source/hardware limitations,
all negative results and all failures remain part of the evidence.

The collection had one disclosed controller-termination recovery after
181 archived observations, followed by a second interruption at253. The
original running manifest and raw prefix are
immutable; only job182 has at most one uncertain unarchived earlier attempt.
The continuation preserved the frozen inputs, order, seeds and binaries, with
blocking lock acquisition. See `audit/COLLECTION_PROTOCOL.md`; the historical
342-observation target was not reached and the no-second-continuation rule
ended collection.

Full-state checks replay identities and every payload byte outside measured
operation phases. Mixed workloads rotate key roles and advance versions each
epoch. Exact latency histograms retain sample count and max; P95/P99/P99.9
require at least 1,000/10,000/100,000 samples respectively. A single maintenance
event is reported as an event duration, not a tail percentile. The full
lifecycle total sums measured construction, operations, maintenance and
regrowth; fixture creation, oracles and reporting are excluded. Every key is
synchronously removed before terminal handle close, which is separately
diagnostic because Kevy frees empty tables on a detached thread.

Observed memory quantities keep table allocation, Kevy internal charge,
direct mapping reservation, and RSS/PSS separate. Formal heap-request census
was planned but has zero completed observations; no allocator-live total,
cumulative allocation count or transient requested peak is reported.
`capacity()` is an insertion lower bound affected by tombstones, not physical
bucket count. Kevy's direct mmap
is not visible to GlobalAlloc, and mapped bytes are not resident physical
bytes. No exact fragmentation rate or cache-miss count is inferred.

The guest exposes real executions on reported Xeon 8573C hardware, but physical
exclusivity, NUMA and PMU gate #35 remain unresolved. The completed throughput
block covers full defined in-memory Store lifecycles,
with separate native persistence correctness checks. Latency and allocation
census remain incomplete; cross-product durable throughput and a fixed-arrival
service SLO are not certified.
No main merge is part of this research handoff.
