# Q8: capacity evolution and necessary retirement work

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
choice for F7 and Q8, not a claimed effect of the engine patch. Both use the
trusted-key FxHasher family already provided by Kevy;
this does not change Nazo-State's production RandomState default. Hash call
boundaries and routing remain each implementation's own complete path.

`PLAN.json` defines the finite campaign; `run.py` runs fresh processes serially
under the existing shared timing lock. `build.py` binds source-before/after,
Rust 1.100.0, dependencies and separate normal/census ELF files. No allocation
counters run in the ordinary timing executable. Source/hardware limitations,
all negative results and all failures remain part of the evidence.

Full-state checks replay identities and every payload byte outside measured
operation phases. Mixed workloads rotate key roles and advance versions each
epoch. Exact latency histograms retain sample count and max; P95/P99/P99.9
require at least 1,000/10,000/100,000 samples respectively. A single maintenance
event is reported as an event duration, not a tail percentile. The full
lifecycle total sums measured construction, operations, maintenance and
regrowth; fixture creation, oracles and reporting are excluded. Every key is
synchronously removed before terminal handle close, which is separately
diagnostic because Kevy frees empty tables on a detached thread.

Memory is reported as separate quantities: table allocation, heap requests,
direct mapping reservation, and RSS/PSS. `capacity()` is an insertion lower
bound affected by tombstones, not physical bucket count. Kevy's direct mmap
is not visible to GlobalAlloc, and mapped bytes are not resident physical
bytes. No exact fragmentation rate or cache-miss count is inferred.

The guest exposes real executions on reported Xeon 8573C hardware, but physical
exclusivity, NUMA and PMU gate #35 remain unresolved. This is complete in-memory
Store-path research with separate native persistence correctness checks, not
cross-product durable throughput or a fixed-arrival service SLO certification.
No main merge is part of this research handoff.
