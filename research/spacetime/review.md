# Independent review of the sequential spacetime prototype

Review date: 2026-11-29 (Asia/Shanghai).

Reviewer did not implement this code. The review did not read other external
parallel research issues, branches, or candidate results.

Initial working-tree review base: `021939b62d2d9debd14dc95ab956a96d6b9698bf`.
Files reviewed:

- `research/spacetime/prototype/src/lib.rs`
- `research/spacetime/prototype/src/bin/bench.rs`
- `research/spacetime/candidates.md`, `model.md`, and research README/STATUS.

Initial file SHA-256 fingerprints (working files, not necessarily committed at
the review base):

| File | SHA-256 |
| --- | --- |
| `src/lib.rs` | `b282cefedcb932c4986a29e3b172c1fd022f5a221461b93306f248e20a31f01d` |
| `src/bin/bench.rs` | `e746008ada4ddaa98b00bb06415d140d49783d09f65bfd98b1ba72e48564aae1` |

## Verdict at this review checkpoint

No blocking sequential correctness defect was found in the inspected deadline
logic, conservative-minimum repair, heap back-pointers, or slot reuse. The code
is suitable for local component experiments after the reporting qualifications
below are applied. This is not a proof of an original algorithm, and it provides
no evidence of an improvement to the complete concurrent, transactional,
crash-durable engine.

The model itself is appropriately narrower than a universal claim: it preserves
negative cases, distinguishes semantic unification from implementation, and
names relevant prior art. The implementation has additional representation and
cost details that must be stated when mapping model claims to measurements.

## Findings that affect interpretation

### R1 — Fixed-size theoretical leaves are not the prototype's cells

**Importance:** Must be addressed before claiming the theoretical cleanup bound
for measured code.

`model.md` M3 assumes at most `B` physical slots per leaf. `Cells` actually holds
a `HashMap` per cell with no occupancy cap. Hash concentration can place all
records in one cell. Moreover, `HashMap::retain` work is related to allocated
capacity, whereas `SweepStats.examined` adds the number of resident records.

The appropriate implementation-level bound is tree/certificate visitation plus
the sum of capacities of selected maps, with remaining key/removal costs stated
separately. The fixed-`B` expression remains a valid conditional model claim,
not a bound for unrestricted prototype cells. `examined` must not be presented
as actual bucket inspections, cache loads, or bytes touched.

**Author response received:** Accepted. The prototype README/results will
explicitly state this distinction and the capacity-sensitive cost. The reviewer
has not yet reread the final reporting edits at this checkpoint.

### R2 — Heap comparison includes a different key/value layout

**Importance:** Must be addressed before attributing cross-engine differences
solely to expiration indexing.

`FlatStore`, `TreeStore`, and `ScanStore` use the same partitioned maps with
inline records. `HeapStore` uses one global key-to-slot map, an arena containing
records, and a heap of slot indexes. Heap lookup consequently has an additional
dependent access, while table capacities and load distribution also differ.
That is a reasonable native implementation of an indexed heap, but it is not a
same-layout index substitution.

Tree versus flat is the direct same-layout ablation. Comparisons against heap
can establish tradeoffs between these complete sequential component designs;
they cannot isolate the cost of the timer mechanism alone. No change to the
heap implementation is requested merely to make it look similar.

**Author response received:** Accepted; this distinction will be explicit.

### R3 — The initial `scanned_cells` output mixes considered and scanned cells

**Importance:** Metric-label correction before plots or tables use this field.

`SweepStats.cells` deliberately counts all considered cells for flat/scan, but
only actually scanned due leaves for tree. The initial benchmark serializes the
value as `scanned_cells` for all engines. During a no-due sweep, flat can report
`M` while it scans zero leaf maps. That name is therefore unsuitable for a
uniform cross-engine comparison.

Either rename the field and document the per-engine meaning, or expose distinct
considered-cell and scanned-cell counts. The most unambiguous choice is to
increment a scanned-leaf count only when `Cells::scan` runs.

### R4 — Renewal-only results do not include the deferred repair debt

**Importance:** Scope of an experimental conclusion.

`renew_extend` and `renew_shorten` time renewals only. They do not execute the
eventual cleanup that consumes stale summaries. These are legitimate operation
cost measurements, but cannot establish total lifecycle savings. The separate
`renew_min_sweep` scenario does count interleaved cleanup and successfully
exercises the known adversary.

Label renewal-only measurements as such. To make a claim about renewal plus
cleanup, add or use an equal-clock interleaved/settling workload that charges the
deferred work to the same trial. Do not sum independently run medians into an
unmeasured composite workload.

### R5 — Logical operation counters and process RSS have limited meanings

**Importance:** Avoid converting diagnostic counters into unsupported physical
cost or memory-efficiency claims.

- `summary_reads` counts eligibility probes, not repair loads or all hierarchy
  reads. `summary_writes` counts logical auxiliary-index slot changes, not
  machine stores or cache coherence traffic.
- `examined` in cell stores counts records presented to retain; heap counts
  actually removed due roots. It omits the heap's terminal not-due root and the
  records accessed during sift comparisons. This is not a complete record-touch
  count for the heap.
- `summary_nodes` counts different types: an `Option<u64>` certificate versus a
  `usize` heap slot. Equal node counts are not equal metadata bytes. The model's
  eight-byte-summary estimate is conditional, not the actual size of this
  prototype's `Option<u64>`.
- `process_high_water_kib` includes keys, the precomputed operation order,
  allocator state, code, and other process memory. In the initial harness an
  operation-order vector is allocated even for sweep scenarios. The value is
  useful process provenance, not the size of the data structure itself.
- `table_capacity` is explicitly a sum of HashMap capacities. It is neither
  bytes nor the raw number of table buckets, and excludes heap arena/free-list
  capacities.

The existing code comments already explain several of these limitations. The
result presentation must preserve them rather than dropping them in a chart.

## Correctness paths checked

### Deadline semantics

All four stores use `now < deadline` for visibility and remove finite deadlines
at `deadline <= now`. `None` is genuinely separate from `Some(u64::MAX)`.
Renewal checks current liveness before replacement, permits a new deadline in
the past, and leaves physical removal to `sweep`/`remove`. `remove` returning an
expired resident value is explicitly the contract. These behaviors agree.

The mathematical model assumes nondecreasing observations. The prototype passes
an explicit `u64` rather than enforcing clock monotonicity. This is acceptable
for a research component; it is not a persistent-clock or restart policy.

### Conservative minima and the tree

Insert/renew lowers a leaf bound using minimum. Extension, removal, and finite
to no-deadline replacement can leave an early bound, which only causes extra
work. An actually due record therefore still has a due leaf and due ancestors.

`TreeStore::lower` may stop once an ancestor's bound is unchanged: because its
children's minimum is unchanged, all higher exact child minima remain valid.
`visit` scans selected leaves and recomputes parents after recursive visits.
The `cells == 1` root-as-leaf case is handled. No concurrent raise/lower race
exists in this sequential `&mut self` implementation; it would require a new
proof in a concurrent implementation.

### Indexed heap and reuse

Each finite resident has one heap entry and an arena back-pointer. Updating a
deadline repairs upward if necessary, otherwise downward. Removing an arbitrary
entry clears its back-pointer, moves the former last entry, fixes that entry's
back-pointer, and repairs the new position. Finite-to-None changes remove the
timer before the slot is reused. Replacement updates the existing slot.

Every physical slot retirement removes its timer, so there is no outstanding
per-key timer that can target a replacement. The absent generation counter is
therefore not a bug in this design. An implementation that later leaves stale
timer events would need to revisit this conclusion.

### Benchmark semantics

The mixed deterministic key generator and operation order are reproducible.
Warmup and oracle checks are outside the measured interval. Read TTL checks use
the same explicit instant, so the benchmark does not accidentally compare
different clock-sampling costs. Minimum-renewal adversarial cycles renew before
the old deadline and sweep at that deadline; they do not revive expired keys.

The stores are selected through a generic runner, avoiding a dynamic-dispatch
tax on just one candidate. Assertions check the resulting membership, removal
counts, and checksums. No external engine or durability comparison is executed
by this harness.

## Verification actually executed by this reviewer

Compiler invocation:

```sh
~/.cargo/bin/cargo +1.100.0 test --manifest-path research/spacetime/prototype/Cargo.toml
~/.cargo/bin/cargo +1.100.0 build --manifest-path research/spacetime/prototype/Cargo.toml --bin spacetime-bench
```

At the inspected snapshot: **7 unit tests passed**, with no failures. This
includes maximum finite deadline, renewal boundary/shortening, stale minimum
and replacement behavior, fully colliding keys, empty tree skipping, the
concentrated-renewal counterexample, and 10,000 randomized heap/scan transitions
with heap-structure validation.

An independent debug smoke matrix then invoked the benchmark for all four
engines, all nine scenarios, three partition modes, and cell counts `1`/`16`.
Each invocation used `n=128`, `ops=1024`, and `cycles=16`. The harness parsed each
JSON row and required identical `checksum`, `removed`, `resident`, and
`timed_ops` across engines for each workload. **216 invocations passed.**

These smoke invocations validate benchmark execution/semantics only. Their debug
timings were not retained or used as hardware performance evidence.

## What this review supports

The tested component can demonstrate that a root minimum avoids scanning all
flat summaries when nothing is due, that monotone renewal can leave summaries
unchanged, and that stale minima can force a full cell scan with no expiration.
Real timings can quantify those tradeoffs under the documented layout and
workload.

The review does not support claims of arbitrary-key asymptotic superiority,
bounded physical reclamation, zero reader synchronization, multi-key atomic
commit, serializability, crash recovery, or a new general-purpose space–time
storage algorithm. None of those mechanisms is implemented by these files.

## Pending follow-up

The author is adding a separate shared-cohort component and integration tests.
They were not present in the initial review snapshot above and are not approved
by this checkpoint. A follow-up will inspect their semantics and the final
metric/reporting corrections.

## Follow-up 1 — Reporting corrections and independent differential tests

The reviewer reread the new prototype README and revised benchmark. The
requested R1/R2 distinctions are now explicit: actual selected-HashMap capacity
costs, lack of bounded leaf occupancy, and heap representation differences.
R3 is addressed by renaming the JSON field to `cell_visits` and documenting its
per-engine meaning. R4 is addressed by preserving the renewal-only scope and
adding `renew_extend_lifecycle`, which times two sweeps in the same run and
verifies complete removal. R5's diagnostic-counter and process-RSS limits are
now explicit in the README; unused operation-order allocation was removed from
sweep-only workloads.

The new `tests/differential.rs` was inspected. Its BTreeMap oracle does not share
the expiration index implementation. It checks exact boundaries, replacement,
mixed updates, capacity growth/partial draining/reuse, and 37,448 short histories
for each of three partition modes. The reviewer independently reran tests:
**7 unit plus 4 integration tests passed**. The four integration tests include
112,344 exhaustive-history cases in total; this is bounded exploration, not a
formal proof of unbounded executions.

The new lifecycle benchmark was independently smoke-tested for all four
engines, all three partitions, and cell counts `1`/`16`: **24 additional
invocations passed**, with `n=128`, `ops=1024`, `cycles=16`. Every run recorded
two sweeps, 128 removals, zero final residents, and 1,026 counted logical
operations. Cross-engine checksums agreed. No debug timing claim is made.

Follow-up file fingerprints:

| File | SHA-256 |
| --- | --- |
| `prototype/README.md` | `4703267d2f56080d3baa5a9b910ae30ab4d20d3572f877861d4a64c9c00ec8b3` |
| `prototype/src/bin/bench.rs` | `6dfa330f28666caf58a7f2a8ebad1f7f376e866b5f229c0f72deec51daca44d3` |
| `prototype/tests/differential.rs` | `a42ccde4e97c90d2de44135402d182d406678a1494efc1623f1b08a97c7d8a60` |

These changes resolve the initial interpretation findings for the inspected
component documentation. Final result tables must retain the same distinctions.
The approval scope remains sequential component experimentation only.

## Follow-up 2 — Restricted shared-lifetime domains

The reviewer independently inspected `prototype/src/cohort.rs` and
`prototype/src/bin/cohort_bench.rs` after their registration. No blocking
correctness issue was found within their declared contract.

The contract is deliberately restricted: group membership is fixed at
construction, all members capture generation zero, each group has one shared
lease, and members cannot be rebound into a later generation. Both
implementations maintain this same relation. SharedDomain checks the group's
lease/generation on reads; MaterializedDomain writes the result into its member
records using a prebuilt reverse membership index. The different read and update
costs are the intended representation tradeoff.

Specific checks:

- Finite deadlines are exclusive and `Some(u64::MAX)` remains finite.
- Renewal requires the current group lease to be live, including after a group
  was invalidated. Renewing that now-empty later generation does not revive its
  old members.
- An unchanged deadline avoids unnecessary per-member work in the materialized
  comparator. After first invalidation, repeated invalidations/renewals do not
  walk permanently invalid fixed members again.
- `checked_add` rejects generation exhaustion before mutating either group or
  member state. Counter wrap cannot recreate generation zero.
- All invalidated records remain resident in both implementations. There is no
  hidden physical reclamation in the shared design and no claimed `Drop` work.
- Allocation diagnostics measure known Vec capacities times element sizes.
  They exclude HashMap storage bytes and allocator overhead; those exclusions
  remain part of the metric contract.
- Single-engine benchmark runs verify their read checksum against the workload's
  independently computed expected checksum. Every member is checked on both
  sides of its final lease boundary, and invalidation followed by renewal checks
  permanent absence and unchanged resident count, outside operation timings.

The reviewer noticed that the original randomized test could invalidate both
groups early and reduce almost all later comparisons to `None == None`. The
author strengthened it before completion: a long live prefix now exercises
renewals, followed by invalidation of just one group while the other remains
live. A singleton-group case was also added. This is a verification improvement,
not a discovered implementation failure.

Independent execution by this reviewer:

```sh
cargo +1.100.0 test --manifest-path research/spacetime/prototype/Cargo.toml --locked --lib cohort
cargo +1.100.0 build --manifest-path research/spacetime/prototype/Cargo.toml --locked --bin cohort-bench
```

All **7 cohort unit tests passed**. Six tiny functional benchmark invocations
also passed: `n=16`, `groups` in `{1,16}`, `reads=16`, `renews=16`, `seed=1`, and
`engine` in `{shared,materialized,both}`. The reviewer checked equivalent
checksums, exact operation counts, boundary/no-revival flags, retained 16
records, and invalidation member writes of 16 for materialized versus zero for
shared. No timings from these debug runs are reported or used.

Reviewed file fingerprints:

| File | SHA-256 |
| --- | --- |
| `prototype/src/cohort.rs` | `571a0aeb936881e15222e160baa4d228f2a896f5eed90d1c9778732b960bf71e` |
| `prototype/src/bin/cohort_bench.rs` | `a057a9869c6db047829a9a271ba9d7cdae74c32047f568083439ae23b1b25f2f` |

**Conclusion:** This supports a controlled experiment on the known benefit of
real shared lifetime domains, with explicit read indirection and metadata costs.
The `groups == n` comparison is necessary to show what remains when members
share no lifetime. The code does not prove a solution for arbitrary independent
TTLs, dynamic/reusable group membership, overlapping subsets, concurrent
publication, or persistent recovery. It does not establish originality.

## Final reviewer disposition

The inspected local experiments and their corrected scope are acceptable for
this research stage. No unresolved blocking implementation finding remains in
the reviewed files. Formal performance conclusions still depend on the actual
source-pinned, isolated measurements and must preserve these semantic/counter
limits. This disposition does not authorize merging production changes or
claiming a whole-engine concurrency/persistence breakthrough.

## Final workload-layout amendment

After the functional checks above, the author changed cohort workload membership
from strided `index % groups` to contiguous
`floor(index * groups / n)`, computing the product in `u128`. The reviewer read
this amendment without running further builds or tests, as requested before the
author's final isolated measurements. It gives both implementations the same
group arrangement and permits the materialized comparator to update neighboring
records. The generated arbitrary-looking keys and exact visibility contract are
unchanged. The `groups == n` case still has exactly one member per group.

Final `cohort_bench.rs` SHA-256 observed by the reviewer:
`02d7cd9ee91fa07b0411205de7dbf82b6451cea456034e8e1eb5240f49e6c091`.
`cohort.rs` remains at the fingerprint in Follow-up 2. The earlier six tiny
functional invocations apply to the pre-amendment workload generator; final
execution validation and measurements are the responsibility of the author.
This read-only amendment review found no new correctness blocker.
