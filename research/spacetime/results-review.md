# Independent review of the first measured spacetime components

## Scope and decision

This review covers the retained component and fixed-membership cohort measurements produced from **`beb66218b8b0ede5d3619b82b5ab6bbf7d27964a`**, relative to the production baseline `306d40af3cbf2fa591ddc7735064078ce2000903`. It reviews the frozen source, raw CSV, manifests, generated summaries, and runner contracts. No performance experiment was run by this reviewer during this results review, and no repository source was edited. The original prohibition on reading other external parallel research tracks was maintained.

**Decision:** the data can be published as a reproducible diagnostic component experiment and as evidence of specific negative results. It does not establish an original storage-model breakthrough, a generally superior expiration structure, or equivalent full-engine concurrency/durability performance. Two stronger comparators are necessary before attributing the conspicuous apparent wins to the proposed structures: a flat certificate array with one global minimum, and a heap that does not sort equal deadlines by key. A third, direct singleton-domain representation, is needed before interpreting the singleton cohort rows as an advantage for shared lifetime metadata.

The current working tree has begun implementing stronger comparators. Those edits are **not** evidence for the measurements reviewed here. Further results must retain their own source commit and executable identity; the first round should remain intact as a record of hypotheses and comparator defects.

## 1. Data integrity and provenance

Sources reviewed:

- `research/spacetime/results/components/{trials.csv,summary.csv,summary.md,manifest.json}`.
- `research/spacetime/results/cohorts/{trials.csv,summary.md,manifest.json}`.
- `research/spacetime/results/validation.json` and the two experiment runners.
- Frozen `research/spacetime/prototype/src/lib.rs`, `src/bin/bench.rs`, `src/cohort.rs`, and `src/bin/cohort_bench.rs` at the measured commit.

Independent CSV checks found:

| Check | Result |
| --- | --- |
| Component rows | 490, forming 98 engine/workload groups |
| Cohort rows | 40, forming 8 engine/workload groups |
| Repetition coverage | Every group contains exactly trials 0, 1, 2, 3, 4 |
| Sequence identifiers | Unique in each CSV |
| Matched component outcomes | No disagreement in checksum, removed count, resident count, or timed operation count across engines sharing the same input |
| Matched cohort outcomes | No disagreement in checksum, phase operation counts, post-invalidation residency, or boundary/no-revival check flag |
| Component summary arithmetic | Median, minimum, and maximum agree with raw `ns_per_op` values for every summary row |
| Timing normalization | Raw `ns_per_op` differs from `elapsed_ns / timed_ops` by at most 0.000050000003 ns, consistent with decimal rounding |

Both manifests record a clean source tree, Rust 1.100.0, a deterministic shuffled case order, and child execution pinned to CPU 0. The component binary SHA-256 is `c0e80e5ff7f97113ab6462c401808ef045400b673a48e5cd94993ab2839e6273`; the cohort binary SHA-256 is `d66fac9f5572997aa8088de870646a576f7c8c25a74f52a7b4df3354d641dad8`. The manifest explicitly identifies a virtualized host and makes no dedicated-host or frequency-isolation claim. Cgroup CPU/memory limit files were unavailable. Pinning does not establish exclusive use of a physical core.

The validation record reports successful baseline and prototype tests, bounded histories, random traces, smoke cases, and Clippy checks. This is consistent with the earlier independent source/correctness review. Those checks support the explicit sequential contract; they do not validate a new concurrent or persistent implementation, because the measured components do not contain one.

## 2. Blocking interpretation finding: the no-due result does not isolate a tree benefit

For `n=262144, cells=4096, uniform, no_due_sweep`, the medians are:

| Engine | ns per sweep | Certificate/root probes over 1,024 sweeps | Records examined |
| --- | ---: | ---: | ---: |
| Flat | 13,659.3896 | 4,194,304 | 0 |
| Tree | 11.8828 | 1,024 | 0 |
| Heap | 13.1338 | 1,024 | 0 |

The displayed flat/tree ratio is 1,149.509. This establishes the cost of repeatedly enumerating all flat certificates versus testing one root. It does **not** establish that a binary hierarchy is necessary for the benefit.

One global lower bound `G` is sufficient to reject an entire no-due sweep. Let cell certificates satisfy `L_i <= min(current finite deadlines in cell i)` and let `G = min_i L_i`, treating no deadline as positive infinity. An earlier insertion or renewal lowers the affected `L_i` and `G`; extension and deletion may safely leave both early. If `G > now`, every record is live. When `G <= now`, the ordinary flat pass can filter due cells and recompute `G` while visiting the existing array. This preserves the same sequential exact visibility and complete-sweep semantics.

Therefore, **GlobalFlat is a necessary simpler comparator**, not an optional optimization after declaring tree success. The hierarchy's remaining potential benefit is locating a small due subset after the global bound says that some work is possible. The no-due result alone cannot distinguish the hierarchy from one additional aggregate field.

## 3. Blocking interpretation finding: the frozen heap orders equal deadlines unnecessarily

At the measured commit, `HeapStore::earlier` compares `(deadline, key)`. The public contract only requires exact visibility and removal of expired records. It does not require a deterministic key order among equal deadlines, nor does `sweep` return an ordered sequence.

The `dense_sweep` workload sets every deadline to 10. Ordering those records by key forces heap maintenance during essentially every root removal. With a comparator that considers deadline alone, replacing the root with the last equal-deadline entry already satisfies the min-heap property; no downward swap is required. The index removal and slot retirement still occur, so this does not assert that removal becomes free or that all heap costs vanish.

For `n=262144, cells=256, uniform, dense_sweep`, the frozen heap median is **351,739,439 ns**, with median **17,160,102 logical auxiliary-slot writes**. The tree median is 2,696,671 ns. The approximately 130-fold timing ratio cannot be presented as an intrinsic cell-versus-heap advantage when the heap is performing an extra ordering task absent from the API.

The minimal repair is to remove the key tie-break and rerun under a new frozen source identity. More generally, a complete threshold sweep is weaker than a request to enumerate every expired item in total sorted order. Filtering and rebuilding an index, or a justified dense/all-due path, can also preserve the interface. Such alternatives need not all be implemented now, but claims against the whole class of heaps would require accounting for them. The measured frozen heap is one implementation, not a lower bound for every index with a heap.

## 4. Dense flat/tree timing differences are not established structural wins

For the same `n=262144, cells=256` dense case, both flat and tree examine and remove exactly 262,144 records, with identical reported table capacity. Flat performs 256 certificate probes and writes; tree performs 511 of each. The input traversal is over the same cell layout.

The elapsed values, ordered by trial number, are:

| Trial | Flat ns | Tree ns |
| ---: | ---: | ---: |
| 0 | 2,639,136 | 2,591,220 |
| 1 | 6,601,133 | 6,833,448 |
| 2 | 6,605,587 | 2,583,023 |
| 3 | 2,765,827 | 14,806,788 |
| 4 | 7,087,135 | 2,696,671 |

Thus the displayed 2.448 flat/tree median ratio is arithmetically correct, but is not accompanied by a reduction in filtering work. The full-scan reference also exhibits low-millisecond and higher-millisecond groups. These samples are compatible with substantial environmental/timing variation; the data do not identify its cause. No claim about scheduler pauses, cache misses, compiler effects, or a specific cause should be made without evidence.

Five repetitions with this spread do not establish a repeatable 2.448-fold structural improvement. Preserve the raw observation, and classify the causal interpretation as unproven. The `cells=4096` dense medians are much closer (6.884 ms flat versus 6.716 ms tree), with large overlapping ranges there as well.

This concern also applies to near-parity read and ordinary-renewal ratios. Values such as 1.01 or 1.05 should not become design conclusions merely because a table prints three decimal places.

## 5. Evidence for a narrower hierarchy effect, with its maintenance cost

The one-due case provides a more specific positive observation. At `n=262144, cells=4096, uniform`, flat and tree filter the same selected cell; the median resident count examined is 62. Flat performs 4,096 certificate probes, while tree performs 25. Median sweep time is 6,711 ns flat versus 2,262 ns tree. The tree samples range from 2,212 to 2,367 ns; flat samples range from 5,300 to 6,861 ns.

This is consistent with a hierarchy reducing discovery work once some expiry is due. A global sentinel alone would not avoid the flat pass in this case. It is a defensible, narrowly scoped result from this experiment. It is not a general win: the heap median is 1,744 ns and removes the sole timed record without scanning the other residents of its cell. Setup is excluded from these single-sweep timings, so the measurements do not yet establish that the hierarchy repays its construction and update maintenance in an ongoing application.

That maintenance cost is directly visible in `renew_shorten`. At `n=262144, cells=4096`, flat performs 1,000,000 certificate writes; tree performs 13,000,000. The medians are 97.4682 versus 416.4375 ns per renewal. The generator deliberately issues globally decreasing new deadlines, so every update lowers the root and traverses the entire height. This is a valuable adversarial case and a concrete failure of any claim that all renewal directions are cheap. It is not a measurement of the expected behavior of arbitrary shortening workloads: the new-global-minimum assumption must remain explicit.

Pure extension and `renew_extend_lifecycle` are separate experiments. The latter includes two final complete cleanup calls, improving the accounting of deferred work, but does not justify treating pure extension timing as a full lifecycle result. Its timing is still divided by roughly one million renewal operations, so it is an aggregate sequence cost, not a cleanup tail-latency measurement.

## 6. The stale-minimum adversary defeats reduction of record visits

`renew_min_sweep` repeatedly extends one currently minimum-bearing record in each occupied cell and then sweeps at the old deadline. No record expires. This is an explicit test of deferred certificate repair.

For `n=262144, cells=256, uniform`, both flat and tree examine **4,194,304 records = 16n** and remove zero. Flat performs 4,096 certificate probes and writes; tree performs 8,176 of each. Their sequence medians are 7,368.6797 and 7,429.3179 ns per mixed API operation. Heap examines zero expired roots and makes 16 root eligibility probes across the sweeps, although its renewal work still maintains the index.

With 4,096 cells, flat and tree still examine the same 4,194,304 residents. Tree performs 131,056 eligibility probes versus flat's 65,536. A hierarchy over the same stale leaf certificates does not make a false-positive leaf precise; it only changes how potentially due leaves are found.

The concentrated input gives the same lesson even where the measured tree time is lower: both engines examine 1,048,576 residents over 16 sweeps of 65,536 records. Tree skips the many empty cells, but it does not avoid rescanning the occupied cell. Any conclusion of “renewal made reclamation work proportional to actual expirations” is contradicted by these counters.

The actual scan cost remains a function of selected `HashMap` capacity, not just resident count. The bounded-leaf theoretical candidate and the unbounded `HashMap` prototype must stay distinct. For this prototype, a useful cost expression is the number of visited hierarchy nodes plus the sum of selected table capacities. `examined` only records residents passed to filtering; it omits empty/tombstone bucket work.

## 7. Cohort results support a restricted representation tradeoff

The cohort experiment has stronger assumptions than arbitrary independent per-key TTL:

- Membership is fixed before measurement.
- Every group has one exactly shared lease and all members initially capture generation zero.
- Renewal is allowed only while the old group lease is live.
- Invalidation advances the checked generation; later renewal cannot revive old members.
- No member is rebound, and all records remain resident after invalidation.

Both representations satisfy those same assumptions. Contiguous member layout is shared by both engines; materialized renewal visits adjacent records, avoiding the earlier possible strided-layout handicap.

For many members per group, the work reduction is real at the logical-operation level. With `n=262144, groups=256`, 2,000 materialized renewals write 2,048,000 member deadlines, and one invalidation of every group writes 262,144 member validity fields. Shared metadata performs neither class of member write, instead changing group state. The median read time rises from 50.25 to 63.01 ns, consistent with the shared representation requiring another group lookup. The corresponding renewal and invalidation medians are substantially lower.

This is evidence for the familiar amortization available when many objects already share one lifetime. It is not evidence that independent TTLs have been compressed without a semantic assumption. It also is not a physical reclamation result: no member payload is collected and no outstanding reader is tracked.

The singleton rows correctly test the loss of multiplicity: materialized renewal performs exactly one member write per operation, and shared renewal performs one group write. However, the materialized singleton layout retains both a group lease and a per-record deadline/valid flag, plus one `Vec` reverse index per group. Its group bookkeeping remains more expensive than the shortest representation of one independently expiring value.

Consequently, the observed singleton renewal advantage (for example 62.94 versus 7.34 ns at `n=262144`) does **not** establish an advantage from lifetime sharing. A direct singleton comparator should fuse the value and lease/generation in the record addressed by the key index, with the group identifier resolving directly to its record slot. It need not allocate a one-element reverse vector or duplicate the lease into a second object. This comparator must preserve the current no-revival and renew-after-invalidation behavior; simply dropping the group semantics would not be equivalent.

The reported allocation-byte totals similarly compare these particular representations. For singleton groups, materialized allocations are `32n + 48n + 8n = 88n` bytes, versus `24n + 24n = 48n` bytes for shared. That difference is not an information-theoretic saving: the direct representation can remove the redundant structures. All such allocation counters exclude the key hash table and allocator overhead.

## 8. Cohort timing precision and mixed-workload claims

Shared renewal with 256 groups takes only a few microseconds for the complete 2,000-operation phase, and shared invalidation of 256 groups takes well below one microsecond in some trials. For example, 1.79 ns per group represents an approximately 458 ns total phase. These measurements can demonstrate a very short path in this executable, but do not support highly precise universal cycle costs or stable large speedup ratios across machines.

There are also conspicuous outliers, such as the `n=262144, groups=256` materialized read trial at 216.366 ns per read against other trials around 47–62 ns. The cohort summary currently shows medians without ranges; the raw CSV is essential to interpretation. Adding ranges or explicitly directing readers to them would improve the presentation without requiring another experiment.

The experiment separates reads, renewals, and invalidations into phases. An overall application improvement depends on their frequencies and locality. A valid analytical break-even form is

`reads * extra_shared_read_cost < renewals * saved_renewal_cost + invalidations * saved_invalidation_cost`.

Inserting separately measured medians into this expression produces an estimate under explicit assumptions, not a measured mixed-workload throughput result. It should not be labeled as such. In particular, singleton reads are slower in the shared representation, and no update multiplicity is removed there.

## 9. Metric and equivalence boundaries

The following boundaries are material to every conclusion:

| Item | Supported interpretation | Unsupported interpretation |
| --- | --- | --- |
| Exact deadline | Explicit-time `get` rejects `now >= deadline`; complete `sweep(now)` removes all expired residents | Autonomous wall-clock notification or a bounded cleanup lag without a scheduler |
| Component equivalence | Same sequential volatile API and trace outcomes | Equal transaction isolation, lock behavior, durable acknowledgement, or recovery behavior |
| `summary_writes` | Logical auxiliary-slot changes | CPU stores, cache-line traffic, or equal bytes per count across engines |
| `summary_reads` | Eligibility checks only | All memory reads during tree/heap maintenance |
| `examined` | Resident records filtered, or expired heap roots removed | Total physical work, bucket visits, heap comparison count, or cache misses |
| `table_capacity` | Reported `HashMap` capacity | Allocated bytes or returned memory; capacity can change without release of the underlying allocation |
| RSS | Whole-process high-water value including the harness | Index-only allocation or memory returned after reclamation |
| Component removal | Entry/slot no longer resident in this structure | General destructor cost, safe zero-copy borrower reclamation, or returning pages to the OS |
| Cohort invalidation | Old captured generations become invisible | Destruction or physical collection of members |
| Median ns/op | Aggregate phase or sequence divided by that row's API count | P99 latency, equal work units across scenarios, or transaction throughput |

Only tree-versus-flat has the same record and hash-table layout in the initial component round. Heap uses a global key index, arena slots, and an indexed heap. Cross-layout timing can compare complete concrete implementations of the narrow API, but cannot isolate the effect of the expiration structure from placement, pointer indirection, and allocation differences.

## 10. Recommended disposition and next concrete evidence

The first round should be retained with these conclusions:

1. **Verified negative result:** a hierarchy of conservative cell minima does not eliminate false-positive leaf scans under repeated minimum extension. The record-visit counters directly establish this.
2. **Verified conditional benefit:** when few leaf certificates are due, hierarchical discovery can reduce certificate enumeration relative to the current flat scan; the selected leaves still incur their full filtering cost.
3. **Verified tradeoff:** globally decreasing deadlines cause height-proportional tree maintenance. Extension-only performance cannot represent this case.
4. **Unresolved attribution:** no-due speedup must be compared with GlobalFlat; dense heap disadvantage must be remeasured without the extra key ordering.
5. **Restricted cohort result:** exact shared lifetimes eliminate per-member update multiplicity while adding read indirection. This is established prior art implemented and measured here, not an originality claim.
6. **Unresolved singleton comparison:** the current materialized reverse-index layout is not the shortest baseline for one member per lifetime domain.

The shortest useful next step is a newly frozen, matched comparison incorporating GlobalFlat, the deadline-only heap comparator, and a direct singleton-domain baseline, accompanied by the same semantic validation and provenance. Unchanged first-round data should not be silently rewritten or ratios computed across different source versions. Further full-engine integration should be justified only by a surviving, application-relevant benefit after these comparisons.

This review supports continuing local component experiments and publishing the falsification evidence. It does **not** authorize a main-branch merge or endorse a claim of unified concurrency, persistence, and reclamation performance. Independent review of any such implementation must cover its actual publication, reader lifetime, transaction, and recovery protocols under equivalent semantics.

## 11. Addendum: independent review of stronger comparator code

This addendum reviews code prepared **after** the first measured commit. It is a correctness and comparator-design review, not a reinterpretation or rerun of the first-round CSV. The reviewer did not implement these changes. No performance measurement was made during this review.

Reviewed file SHA-256 identities:

| File | SHA-256 |
| --- | --- |
| `prototype/src/lib.rs` | `0f820a3c132f050fbdadd811f4b6a1efd8fdfcadbbda0a03442e2ebc45a570f5` |
| `prototype/src/singleton.rs` | `2aacb9426de983d03599c1200c92a2210711b856417a1cc6483ef3f9f40d6016` |
| `prototype/src/bin/cohort_bench.rs` | `c39ecb3ed0747b3b13ddf1399bc4c80ea283ff6e6617b89a5e87f70a3276fddc` |
| `prototype/tests/differential.rs` | `d091ed78b0096973a80eefa54a87911da5eda8ebdf4c76d9a8b4e959024b14bb` |
| `run.py` | `3fa1df5f275f8d9aeeae6204d1675cae64222d1108287436d99db36a851e283a` |
| `run_cohorts.py` | `ec7c879b26354c869ca03a0467f2addd0581195f6c92ac3bf5782cdd1c553d8d` |

Paths in this table are relative to `research/spacetime/`. The next measurement manifest must independently record its actual commit and executable; file identities here are not a substitute for that provenance.

### GlobalFlat

No blocking correctness issue was found. The implementation is a thin composition over the existing flat store and one aggregate field, rather than a second independent record store.

Its stronger invariant is `G = min_i L_i`, while each `L_i` remains a lower bound on the current finite deadlines in that cell. Initially all are infinity. A put or successful renewal lowers one leaf with the new deadline, and lowering `G` with the same deadline preserves the equality. A failed renewal changes neither level. Extension or removal leaves the relevant leaf unchanged, and hence also leaves the equality among certificates unchanged. When the global certificate is due, the full flat pass updates due leaves and folds all resulting leaf values into the next `G`. The not-due branch therefore cannot omit an expired record. `None` remains distinct from the finite value `u64::MAX` throughout.

Metrics count the additional field once in `summary_nodes`, count its assignments in logical writes, and include one eligibility probe even on a skipped sweep. This is consistent with the documented counter meaning. The independent differential harness now includes GlobalFlat in all its configurations and traces. Tests cover stale global/leaf repair, deletion and reinsertion, deadline shortening, failed renewal, and finite maximum deadlines.

The implementation still has the expected limitation: if the global certificate is due but stale, it enumerates all leaves before discovering the next bound. No claim of eliminating stale-leaf filtering follows from this stronger baseline.

### Deadline-only heap

Removing key tie-breaking preserves the required min-heap relation: every parent deadline is no greater than its child deadlines. `repair` can choose either equal-priority child; with equal values, neither upward nor downward movement is necessary. Root deletion, back-pointer repair, slot reuse, deadline shortening/extension, and finite/absent transitions keep the same index bookkeeping.

The new equal-deadline test confirms zero heap-swap writes during equal-deadline insertion/renewal and `4n-2` logical auxiliary assignments for clearing `n` equal-deadline timers. The existing randomized heap-invariant test and independent differential histories also pass with the changed comparator. This supports the revised comparator for local measurement. It does not predict the new elapsed time or validate any old dense-sweep ratio.

### Direct singleton domain

No blocking correctness issue was found. `SingletonDomain` requires exactly one member for every group and distinct keys. The constructor accepts shuffled input, maps each key directly to its group slot, rejects duplicate/out-of-range membership, and stores value, deadline, and generation together.

The fixed-generation reduction is sound under this API: every member initially captures zero and no operation rebinds it. Its visibility is therefore equivalent to `record.generation == 0 && now < record.deadline`, with infinity handled explicitly. Renewal tests the current lease independently of generation, preserving the ability to renew a newer empty generation; `get` continues to reject its old member. Invalidation uses checked addition before assignment, so overflow leaves the record and counters unchanged. Expired leases remain nonrenewable even if the member is already invalidated. These are the same semantics as the two general domain implementations.

The record is the single physical home of both member and group lifetime fields. Counting changes once as `group_writes`, with zero separate `member_writes` and `member_visits`, is defensible and documented. It must not be described as zero lifetime-field updates. All combined record/lease allocation is reported once under record bytes. The key hash table and allocator overhead remain outside these byte totals, as in the other domain engines.

The strengthened runner only selects this comparator when `groups == n`, which is the valid specialization. It generates the same keys, values, deadlines, read sequence, and group sequence for all three implementations. The final-boundary and no-revival checks remain outside timing and apply to the singleton engine as well. The singleton source includes shuffled membership, exact boundary, maximum timestamp, overflow, and independent-array random-trace tests; the random test keeps unaffected groups live for much of the trace rather than rapidly degenerating into all-absent results.

### Verification and disposition

The reviewer ran exactly one correctness command after this review request:

```sh
cargo +1.100.0 test --manifest-path research/spacetime/prototype/Cargo.toml --locked --lib --test differential
```

Result: **22 unit tests and 4 independent differential tests passed**. This included the new GlobalFlat, equal-deadline heap, and singleton tests. No performance run, formatting change, or repository-source edit was made by the reviewer. The parent was explicitly notified that all reviewer compilation/testing had ended before unified formal measurement.

These stronger comparators are suitable for the next frozen local experiment under the existing sequential volatile contract. The concurrency, transaction, persistence, and physical-reclamation exclusions remain unchanged. The review supports measuring them; it does not pre-approve the conclusions of data not yet produced.
