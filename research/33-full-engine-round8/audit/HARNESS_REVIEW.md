# Independent harness source and diagnostic-boundary review

Reviewer role: author of the separate retirement patch, **not** author of this
harness, its phases module, PLAN, or smoke runner. This review is independent of
the harness implementation; it is not an independent review of the production
patch authored by the reviewer. No timing matrix, new engine process, or PMU
measurement was run for this review.

**Finding: no source-level correctness or comparison blocker found for the
declared 21-case memory-mode plan.** Source/binary binding and actual run output
admission remain the campaign runner's responsibility. This finding does not
admit unmeasured performance, fixed-arrival SLOs, durability equivalence, or
unqualified cache-coherence causation.

## Fixed inputs inspected

| Input | SHA-256 |
| --- | --- |
| `harness/src/main.rs` | `1a4e3b57fafed56da4cde1348e95e6f5f7880c9fb28e1ec850510414f6e9e962` |
| `harness/src/phases.rs` | `86e5853c4a2795bbcfc93d617423a85a470bb52f182a5e07ffeefbef0374e377` |
| `harness/src/baseline.rs` | `6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9` |
| `harness/Cargo.toml` | `c7e7f9e47a5c66b4a7adc02117cea77d63b90c3c13990c93a0d5e7cd1768bd75` |
| `harness/Cargo.lock` | `9d732082de712c40b8b28775d9ce083a8f40ef38fb50296411844f027b715f30` |
| `PLAN.json` | `176b4f5de980318943cbf8b4f7daf375713211649e62d748eeba7f1b596ffe8f` |
| Candidate `src/store.rs` at this review | `df582df8ad5d5e9d7067ce7f709736d3406cef93131e7239bc74002b01f9613b` |

`baseline.rs` was compared with `git show ac8f724:src/store.rs`; their full bytes
and SHA-256 agree. The baseline is **F's complete round-seven tree**, including
transaction location reuse, atomic TTL summary and rejected-candidate Drop. It
is not the older main tree `306d40a`, and these names must not be interchanged.
The candidate imports the actual root crate. Both native and byte adapters call
public Store methods rather than a reduced table model.

The native/byte Nazo variants both use the same deterministic
`BuildHasherDefault<DefaultHasher>` and declared shard count. This is an explicit
benchmark hash setting, not an assertion that they instantiate the randomized
default constructor. Kevy retains its own normal hashing and representation.
The release manifest uses ThinLTO and one codegen unit. Source equivalence alone
does not establish equal machine code, allocation behavior or placement.

## Trace, routing and exact completed work

`main.rs:325-378` implements the trace and key selection. For every worker,
`(37 * op + 17 * thread) % 100` permutes all 100 residues in a 100-step block.
`OPS_PER_THREAD` is constrained to a positive multiple of 100, so the declared
read/write ratio is exact for each worker. Every worker completes its full
fixed count. Warmup is exactly 1,000 reads and changes no expected version.

The reviewer independently checked PLAN membership, argument consistency,
read-ratio arithmetic, and total operation counts without importing a summarizer:

- 16 native cases with two variants, five byte cases with three variants;
- three repeats and two distinct throughput/latency passes;
- **282 unique jobs**, with exactly the planned case/backend/repeat/pass cells;
- **1,336,800,000** planned operations;
- every nonempty latency role has at least **400,000** samples if the process
  completes. Empty roles remain empty, not fabricated P99.9 values.

The stride trace is deterministic coverage, not a draw from an independent
uniform random distribution. The `uniform` label describes traversal over the
whole key set and must retain this qualification when discussing locality.

Native keys are explicitly collected by their real Nazo shard ID. For
`per = keys / shards`, each contiguous key group has exactly `per` keys in one
physical shard. For pairs, the mapping
`a = 2 * floor(index / per) * per + index % per; b = a + per`
partitions all keys into distinct pairs spanning **adjacent different shards**.
The `shard` pattern means all workers use the same pair of shards, not that
both keys of a pair occupy one shard. The source does not time a same-single-
shard pair transaction. That path remains covered by semantic tests, not this
performance matrix.

`disjoint` maps point worker t to shard t and pair worker t to shards 2t/2t+1;
the argument guard ensures enough shards. `shard` maps all workers into group
zero (and group one for pairs). In the planned shard cases, `per = 256` exceeds
the eight workers and the distinct 17*t offsets produce different same-step
keys. The generic CLI can admit smaller per-shard groups; do not generalize
that distinct-key property beyond the inspected conditions.

## Native and byte oracles

Native point writes read the current version under the update callback, create
the next native value, publish it, and complete old-value cleanup before return.
Pair reads and writes both use one transaction and verify equal versions.
Pair writes replace both values with the next version. The final oracle counts
each declared write independently of thread completion order.

`txchurn` starts with one resident member per pair. Each atomic write removes
the current member, creates the opposite member at version +1 and destroys
the old owner synchronously. An atomic read requires exactly one resident.
The final check uses the independently counted version and its parity to select
the resident member; it also checks that the other member is absent. The pair
partition and initial fill rule agree. The count is one whole transaction, not
two point operations, and no non-atomic pair read substitutes for the contract.

All resident native payload bytes are checked after the phase. Timed reads
sample actual data behind `black_box`, and results contribute to a consumed
checksum. This provides final-state/content and workload-invariant checking,
not a new exhaustive linearizability proof. The repository's separate model,
history and native ownership tests supply the additional semantic evidence.

Byte adapters use the same 16-byte keys and the same initial and target buffers.
Nazo `read` and Kevy public `get_with` both give a protected borrowed slice.
Nazo's timed SET includes input `to_vec`, public `insert`, and destruction of
the returned old Vec; Kevy's timed SET includes its public `set`. Neither side
has an omitted input copy or a copying GET substituted for a borrow.

The native versioned update and byte idempotent SET are distinct contracts.
Byte reads check embedded full key identity and a varying payload byte; final
validation checks every resident byte against the exact whether-written oracle.
Repeated writes install the same key-specific target. Final state therefore
cannot distinguish every repeated identical SET from a hypothetical lost SET
after an earlier identical write. This limitation is explicitly stated in the
README; the trace still executes and counts every public call. Do not present
this oracle as independently proving each concurrent SET's linearization.

## CPU, scheduling, latency and lifecycle boundaries

`worker` and `execute` (`main.rs:591-735`) have consistent but different scopes:

| Field | Actual scope |
| --- | --- |
| Phase wall | Common epoch, go barrier, all completed operations, worker result construction and joins |
| Phase process CPU | Essentially the same integrated phase, plus endpoint clock overhead; includes any in-process background work |
| Worker CPU | The worker operation loop after go/start-lag and before switch/finish/result reporting |
| Worker switches | RUSAGE_THREAD delta around the loop; endpoint CPU/switch calls also lie inside this slightly wider interval |
| Role latency | Complete public operation and its assertions/checksum contribution, with two clock readings; sample-vector push is after that sample's end |
| Full lifecycle | Store construction/population through final drain/Store Drop, including warmup, worker management, validation and intermediate resource snapshots |
| RSS/PSS | Process snapshots including fixtures, samples, threads, allocator retention and engine state; not engine-only allocation or a continuous peak |

Initial fixture creation and their later destruction are outside the full
lifecycle clock. Latency histograms are merged/sorted and JSON is emitted after
that clock. In contrast, ready/before-Drop smaps reads are included. These
figures must not be called pure library CPU or compared with an unrelated
benchmark whose cleanup/accounting boundary differs.

The coordinator and workers request distinct allowed CPUs. Pin success is
recorded rather than enforced inside the binary: formal admission must reject
or explicitly mark a failed-affinity run, never silently label it pinned.
Affinity in this guest is not proof of exclusive physical cores or NUMA control.
Counts and finishes expose start skew and uneven worker completion; finite
batches still lose concurrency as early workers finish. Closed-loop service
time does not measure a fixed-arrival queue or establish a production SLO.

The histogram retains all integer-nanosecond bins. Nearest-rank indexing and
the 100,000-per-role P99.9 gate are correct. `empirical_p999_ns` is still emitted
below that gate as descriptive data; a report must not substitute it for null
`p999_ns`. There is no timer subtraction or outlier deletion.

Byte cleanup explicitly deletes all resident keys before Store Drop on every
backend. Kevy's payload destruction is therefore observed, but empty table
capacities and its unjoined final free thread can outlive returned Drop.
`cleanup_scope` discloses this. Native Store destruction is synchronous. These
teardown boundaries do not establish fully equivalent reclamation or persistence.

## Large inline values and lifetime instrumentation

The timing `NativeInline` really declares a 4,096-byte array plus version; it
does not replace that array with a pointer. Incoming byte patterns are nonzero,
timed reads consume varying positions behind `black_box`, and final validation
checks every byte. Source review therefore finds observable payload obligations.
The actual normal release ELF must still be inspected for retained array
population/access and the production transaction route.

The normal `NativeInline` and `NativeScalar` have **no custom Drop**. Non-Clone
does not imply an observable destructor. The optimizer may legally omit some
old-value movement when the old array is immediately discarded; this is not a
benchmark correctness bug. A result must describe this payload and must not
claim that every retired 4 KiB owner is copied in either direction. The Vec
case retains real owned-buffer reclamation.

The separate `census` feature adds global constructor/destructor atomics and a
custom Drop even for scalar/inline types. It can check aggregate conservation,
but changes both execution cost and destructor observability. Its ELF cannot
prove the exact normal binary's copies or serve as its throughput result. The
root's per-object tests independently check exact-once native ownership.

## Callback-boundary diagnostic

`phases.rs` is compiled only with the explicit phases feature. The normal build
has no module or callback hook. Sampled operations begin before the public call
and finish after return. A callback RAII guard records entry and exit; on normal
return pre + callback + post equals the complete sampled wall interval.
Sampling every 1,024th operation is systematic and correlated with the 100-step
mix, so role counts must be retained rather than inferred from the whole mix.

Prefix includes hash computation, admission, probe and callback-entry overhead;
**it is not pure lock-wait time**. Callback time includes observation and native
replacement creation. Suffix includes publication, guard release, displaced
owner cleanup and return. Thread CPU includes clock overhead and has a slightly
wider interval than operation wall, so wall-minus-CPU is not a clean off-CPU
measurement. Public byte SET has no callback and correctly reports missing
callback samples while retaining its operation wall/CPU samples.

No phase percentile can be added to another percentile to reconstruct an
operation percentile. The per-sample arithmetic is valid; independently sorted
marginals do not preserve joint rank. The root's final diagnostic extension
also stores each complete sampled tuple and, after merging workers, emits each
role's **64 slowest sampled operations**, ordered by the tuple's own wall time.
Pre/callback/post/wall/CPU therefore remain associated within one actual sample;
the list is not constructed by joining independently ranked marginals. Fewer
than 64 samples naturally produces a shorter list; absent byte-SET callback
fields remain null. Equal-wall ties may be ordered arbitrarily. This subset
does not retain thread/op identifiers or joint data for the remaining samples.
The extra storage and sorting are diagnostic-only; normal timing does not
compile this module. These instrumented timings remain diagnostics and cannot
replace the default-build performance observations.

The earlier 84-case smoke receipt and lifetime receipt describe development
snapshots, not the final uninstrumented source freeze. The existing phases smoke
receipt identifies the inspected main hash but precedes the root's final joint-
sample extension. The extension was re-read here; its final source/ELF binding
belongs to the later build receipt. Author-reported development admission
outcomes were read; this reviewer did not rerun their processes or claim an
independent raw-output audit.

## What the conditions can resolve about bottlenecks

The pair vec64 hot/shard/uniform/disjoint conditions retain the same native
operation, payload, exact mix and per-thread completion contract:

- Hot fixes a single key pair and its two lock words. Shard varies keys while
  retaining those same two locks. A persistent slowdown in both conditions is
  evidence against a unique-key logical conflict being the complete cause.
- Disjoint assigns a separate two-shard footprint to each worker. Improvement
  there supports shared-shard coordination as a limiting mechanism. It does not
  by itself measure cache-line traffic, since the payload/probe working set and
  active-shard count also change.
- Uniform exercises the broad ordinary engine path, including a much larger
  table working set. It guards against promoting a narrow hotspot result at
  the cost of common accesses.
- Vec64, Vec4096 and Inline4096 vary allocation, payload copying and storage
  representation. They help falsify a retirement-buffer win that merely moves
  cost into large native swaps. They are not one-variable hardware experiments.
- Per-worker CPU, sampled public-call phases, context switches and separately
  obtained profiles can connect an observed regression to actual source work.
  Switch counts alone cannot identify a particular lock or syscall as the cause.

The production candidate has a concrete causal intervention: it removes eager
retirement buffers under the existing exclusive shard footprint while retaining
all native work. An independently verified allocation reduction, preserved
callback work, and a full-path suffix/CPU/tail improvement would support that
specific explanation. It would not prove that every prefix reduction is lock
waiting or every CPU reduction is fewer coherence transfers.

The byte SET comparison has another concrete source distinction documented in
`KEVY_SOURCE.md`: the common input copy and displaced-value destruction happen
inside Kevy's public shard guard, while the Nazo adapter includes the same work
inside the timed operation but outside its guard. Hot 64 B/4 KiB conditions can
expose the consequences of that critical-section placement. Representation,
hashing and lock implementation also differ, so the result cannot be assigned
solely to the guard without further evidence. No general lock replacement is
needed to investigate either source-grounded cost.

Before formal results are admitted, the runner must bind actual default and
diagnostic ELF hashes to their unchanged inputs, verify the default output has
null census/phases, validate affinity and operation/role counts, and retain
every planned success, failure, timeout and adverse observation. The inspected
PLAN sets a 90-second process limit and 1,800-second total budget; an incomplete
budget outcome must stay incomplete, not become a selectively shortened result.
