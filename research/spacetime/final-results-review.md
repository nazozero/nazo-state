# Independent review of strengthened spacetime experiments

## Decision and scope

The strengthened experiment supports a bounded research conclusion: **the tested certificate hierarchy does not provide a general renewal/expiration advantage over simpler exact-semantic components, and shared lifetime domains provide a conditional representation tradeoff rather than a universal replacement for independent per-key lifetimes.** The stronger comparators resolve the principal attribution problems identified in the first round.

There is a real narrow benefit from hierarchical discovery when one leaf is due among many. There are also directly demonstrated costs: height-dependent maintenance for globally decreasing deadlines and repeated full selected-leaf scans when renewed minima remain stale. Direct singleton storage removes the previously apparent renewal advantage of the general shared-domain representation over an unnecessarily materialized singleton baseline.

This review supports closing this **local falsification and comparator-validation stage** with those conclusions. It does not establish that every possible space–time model is impossible, does not establish an original performance breakthrough, and does not endorse integration into the production engine or a main-branch merge. Concurrent visibility, transaction isolation, persistence, reader reclamation, and recovery remain outside the measured implementation.

Reviewed source commit: **`36367bb76f39c442255c6cd2c212ca1cd66927bc`**. Production baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.

Reviewed data:

- `research/spacetime/results/strengthened/{trials.csv,summary.csv,summary.md,manifest.json}`.
- `research/spacetime/results/strengthened-cohorts/{trials.csv,summary.md,manifest.json}`.
- First-round CSV only for explicitly labeled cross-round diagnostic checks.

The reviewer used read-only source inspection and Python analysis of retained data. No new performance experiment, repository-source edit, or outside parallel-research inspection was performed.

## 1. Integrity and reproducibility checks

| Check | Independent result |
| --- | --- |
| Strengthened component rows | 520 |
| Distinct component engine/workload groups | 104, each with exactly trials 0–4 |
| Matched component inputs | 130 input/trial groups, each containing flat, global, tree, and heap |
| Matched component outcomes | Checksums, removed counts, resident counts, and timed operation counts agree for every matched group |
| Strengthened cohort rows | 50 |
| Distinct cohort engine/workload groups | 10, each with exactly trials 0–4 |
| Matched cohort inputs | 10 singleton input/trial groups containing all three engines; 10 shared-group input/trial groups containing both applicable engines |
| Matched cohort outcomes | Checksums, read/renew/invalidate operation counts, retained residents, and boundary/no-revival check flags agree throughout |
| Sequence coverage | Exactly 0–519 and 0–49, respectively, without duplicates or omissions |
| Component summary arithmetic | Every reported median, minimum, and maximum checked against CSV; no discrepancy |
| Cohort summary arithmetic | Every printed row recomputed with the runner's formatting; no discrepancy |
| Raw timing normalization | Maximum difference between printed ns/op and `elapsed_ns / timed_ops` is approximately 0.00005 ns, consistent with rounding |

Both manifests record a clean source, the strengthened suite, five trials per case, Rust 1.100.0, a deterministic shuffled case order, and execution pinned to CPU 0. The component binary SHA-256 is `f35a019b049ade2ec3179d19981e67d5c850431f3f326df7be9ee98d3a40d6db`; the cohort binary SHA-256 is `45b7216b26974d779ef63e826e04bad52ee51fb104e579d81699c6a97b572cf2`. All requested cases completed.

The reviewed frozen `lib.rs`, `singleton.rs`, `cohort_bench.rs`, and independent differential test file match the SHA-256 identities recorded in the preceding stronger-comparator code review. This connects the earlier correctness review to the actual measured source rather than assuming that an evolving working tree stayed unchanged.

The environment remains a virtualized Xeon Platinum 8573C host with no exclusive-core or frequency-isolation guarantee. CPU affinity is recorded, but cgroup CPU/memory limit files were unavailable. Five repetitions and preserved raw ranges support descriptive comparisons, not portable nanosecond constants or tail-latency claims.

## 2. No-due pruning requires one aggregate, not a hierarchy

For `n=262144, cells=4096, uniform, no_due_sweep`:

| Engine | Median ns per sweep | Eligibility probes over 1,024 sweeps | Resident records examined |
| --- | ---: | ---: | ---: |
| Flat | 5,189.9102 | 4,194,304 | 0 |
| GlobalFlat | 12.6025 | 1,024 | 0 |
| Tree | 11.1035 | 1,024 | 0 |
| Heap | 12.8789 | 1,024 | 0 |

GlobalFlat, tree, and heap all perform one eligibility check per sweep. The GlobalFlat and tree values remain approximately 12.6 ns and 11.1 ns when the number of cells increases from 256 to 4,096. This is the intended falsification of the first round's large no-due attribution: the binary hierarchy is unnecessary for this asymptotic pruning benefit.

The approximately 1.5 ns difference between GlobalFlat and tree is a local implementation/measurement observation. It is not a new asymptotic advantage. These operations are so short that wrapper and harness costs matter; no subtraction or hardware-counter evidence isolates those costs. It would be excessive to convert this result into a portable “tree is 13.5% faster” claim.

## 3. One-due discovery benefits survive, with a narrower interpretation

For `n=262144, cells=4096, uniform, one_due_sweep`:

| Engine | Median whole-sweep ns | Eligibility probes | Median residents examined | Auxiliary writes |
| --- | ---: | ---: | ---: | ---: |
| Flat | 5,879 | 4,096 | 62 | 1 |
| GlobalFlat | 10,272 | 4,097 | 62 | 2 |
| Tree | 1,620 | 25 | 62 | 13 |
| Heap | 1,302 | 1 | 1 | 2 |

The flat, global, and tree rows filter the same selected cell on each matched input. The hierarchy reduces certificate discovery from a full array pass to one root-to-leaf search with sibling probes. Tree samples are 1,433–1,842 ns; GlobalFlat samples are 8,522–10,524 ns. This supports a narrow positive result for this component and workload.

The 6.341 ratio is **GlobalFlat/tree**, not a comparison against every simpler alternative. GlobalFlat rebuilds its global minimum during its due pass and is slower than plain flat in this case. The corresponding flat/tree median ratio is approximately **3.63**. Both should remain visible when discussing the result; selecting only the larger ratio would exaggerate the general claim.

Heap remains faster by median for this one-finite-timer workload, but its layout and indirection differ from the three cell-based engines. The result does not isolate a purely algorithmic index comparison. Setup is excluded, so these isolated sweeps also do not establish a profitable lifetime tradeoff after paying tree construction and subsequent updates.

The benefit is not reproduced uniformly as the due set grows. For `n=262144, cells=4096, sparse_sweep`, all cell-based engines examine a median 16,200 residents to remove 256 expired entries. Tree uses fewer eligibility probes than GlobalFlat (2,133 versus 4,097), yet has more auxiliary writes (1,313 versus 249) and a higher median elapsed time (83,619 versus 75,920 ns). Flat is 73,829 ns. For 256 cells, tree is also slower by median in the sparse case; for `n=1048576, cells=4096`, the global/tree sparse medians are close with overlapping ranges. Reducing one counter alone does not imply lower overall cost.

## 4. Shortening exposes maintenance cost; extending does not settle the lifecycle question

The `renew_shorten` generator issues globally decreasing deadlines. Each update is a new global minimum, deliberately forcing the entire certificate path to change. At `n=262144, cells=4096`:

| Engine | Median ns per renewal | Auxiliary writes for one million renewals |
| --- | ---: | ---: |
| Flat | 48.2770 | 1,000,000 |
| GlobalFlat | 50.3859 | 2,000,000 |
| Tree | 184.0691 | 13,000,000 |
| Heap | 469.4183 | 64,000,868 |

The tree costs about 3.65 times GlobalFlat by median for this sequence, with the expected `log2(4096)+1 = 13` changed nodes per update. This is both a mathematical worst-case construction for this representation and an observed implementation cost. It must remain labeled as a new-global-minimum workload, not as the average of every possible shortening distribution.

Pure extension medians are close among flat/global/tree, as expected when conservative bounds often remain unchanged. The lifecycle variant includes both final cleanup calls, and still shows no robust broad tree advantage: at 4,096 cells the medians are 48.74 ns per sequence API operation for GlobalFlat and 51.28 ns for tree, with overlapping ranges. That aggregate includes roughly one million renewals and two sweeps; it is not a cleanup latency percentile.

## 5. Renewed stale minima retain the same record-scanning failure

Every strengthened cell-based engine still scans `16n` resident records in the `renew_min_sweep` adversary, while removing zero records. The global bound does not repair stale leaves by itself, and the hierarchy only changes how those leaves are discovered.

| Shape | GlobalFlat / tree residents examined | Removed | GlobalFlat median total sequence ms | Tree median total sequence ms |
| --- | ---: | ---: | ---: | ---: |
| n=262144, cells=256, uniform | 4,194,304 / 4,194,304 | 0 | 14.973413 | 14.759323 |
| n=262144, cells=4096, uniform | 4,194,304 / 4,194,304 | 0 | 20.747641 | 22.184301 |
| n=1048576, cells=4096, uniform | 16,777,216 / 16,777,216 | 0 | 69.419442 | 70.791752 |
| n=65536, cells=4096, concentrated | 1,048,576 / 1,048,576 | 0 | 2.888041 | 2.989090 |

In the uniform 4,096-cell case, tree makes 131,056 eligibility probes versus GlobalFlat's 65,552. In the concentrated case, tree reduces those probes to 400 but still scans the entire occupied cell on each cycle. The concentrated median does not show the large tree advantage suggested by the noisy first-round value; no general speedup should be inferred from that earlier sample.

Whole-sequence times are shown deliberately. The number of timed renewals changes with the number of occupied cells, because the generator renews one marker per occupied cell before each sweep. Comparing the printed ns/API-operation value across shapes can make a larger number of renewal operations look like cheaper cleanup. Within each matched shape the operation sequences are equal; across shapes the denominator differs.

These exact record counts are a stronger conclusion than small timing differences. They refute any claim that this particular conservative-leaf design makes cleanup work depend only on actual expirations under arbitrary high-frequency renewal. They do not refute every possible state-storage representation. The prototype's additional cost from empty/tombstone hash buckets is omitted by `examined`, so it remains a resident count rather than a physical-work bound.

## 6. Equal-deadline heap repair: structural correction verified, cross-round timing attribution rejected

All ten strengthened dense-heap trials across the two cell-count labels report exactly:

`summary_writes = 4n - 2 = 1,048,574`, for `n=262144`.

This agrees with constant root replacement/back-pointer work and no equal-priority sift swaps. The same-seed first-round values range from 17,157,790 to 17,160,154. For each matched trial, subtracting the new count leaves a multiple of four, corresponding to approximately 4.027 million avoidable heap swaps. The old comparator imposed key ordering; the revised comparator only orders deadlines. These source and counter facts support the causal claim that unnecessary equal-deadline heap movement was removed.

They do **not** support attributing the entire elapsed-time change to that modification. Read-only paths in all old/new engines also changed by approximately a factor of two:

| n=262144, cells=256, read_no_ttl | Initial median ns/read | Strengthened median ns/read | Initial / strengthened |
| --- | ---: | ---: | ---: |
| Flat | 71.7795 | 33.3282 | 2.154 |
| Tree | 72.1755 | 33.4968 | 2.155 |
| Heap | 86.3134 | 40.2849 | 2.143 |

Across the 256/4096-cell read-only rows, initial/strengthened ratios are approximately 1.96–2.19. The experiments therefore contain a substantial common cross-round shift whose cause has not been isolated. Affinity and a matching virtual CPU label are insufficient controls for a causal timing comparison. The dense-heap change from approximately 352 ms to 14 ms must not be presented as a measured 25-fold speedup caused solely by removing the tie-break, nor should it be “corrected” by dividing by a guessed environmental factor.

Within the strengthened round, dense heap median time is 13.993 ms versus approximately 2.61–2.65 ms for the cell-based engines at 256 cells. This is a valid observation about these implementations under this workload. It remains a comparison with one heap-based removal strategy. The API does not require sorted output, and a legal filter/rebuild or dense-specialized implementation could have another cost. The result is not a lower bound on the entire class of expiration heaps.

The strengthened dense flat/global/tree medians are nearly equal at both cell counts, with overlapping ranges. The initial 2.448 flat/tree dense ratio has no support as a persistent structural benefit.

## 7. Direct singleton comparison resolves the earlier weak baseline

For `n=262144, groups=n`:

| Engine | Median read ns | Median renew ns | Median invalidate ns/group | Record + group + reverse-index bytes |
| --- | ---: | ---: | ---: | ---: |
| Materialized | 25.2182 | 36.3420 | 5.0318 | 23,068,672 |
| Shared | 43.2767 | 6.1455 | 1.2914 | 12,582,912 |
| Direct singleton | 26.0715 | 5.3380 | 1.5654 | 8,388,608 |

The direct representation preserves the same fixed membership, exact lease boundary, checked generation, and no-revival semantics. Both direct and shared perform one group-field change per renewal/invalidation, with no separate member materialization. The direct representation eliminates the second group dereference and the duplicated group/member placement.

For these rows, the shared read range is 40.178–99.444 ns and the direct range is 25.324–29.485 ns; direct renewal is also lower across the observed ranges. At n=65,536 the same direction holds for reads and renewal. Thus the previous shared-versus-materialized singleton renewal advantage does not survive comparison with a shorter valid representation.

**Direct does not dominate every phase.** Shared invalidation is lower by median: 1.291 versus 1.565 ns/group at n=262,144, and 1.094 versus 1.323 at n=65,536. These are sequential group-array passes. The experiment supports a representation tradeoff and the failure of a universal sharing advantage; it does not support “direct is always faster.” No application throughput has been measured with an interleaved mix of these phases.

The allocation totals exclude the key hash table and allocator metadata. They compare concrete layouts, not minimum space requirements. In particular, under the fixed-membership API every `SharedMember.captured_generation` is always zero and never rebound. A different shared implementation could replace that field with the same constant-zero visibility predicate used by the singleton implementation. Therefore, the current `48n` shared versus `32n` direct singleton byte comparison is not a lower bound for all shared-domain designs. This remaining specialization opportunity does not undo the shown indirection tradeoff or require a further experiment to establish the present limited conclusion.

## 8. True shared lifetimes still remove member-update multiplicity

For `n=262144, groups=256`, the materialized implementation makes 2,048,000 member deadline writes across 2,000 renewals, and 262,144 member validity writes across 256 invalidations. Shared metadata makes zero separate member writes and changes the relevant group fields instead. This is an exact count reduction under the shared-lease assumption.

The medians show the resulting tradeoff:

| Engine | Read ns | Renew ns | Invalidate ns/group |
| --- | ---: | ---: | ---: |
| Materialized | 23.1454 | 1,623.2430 | 2,810.2461 |
| Shared | 28.5998 | 2.3870 | 1.7539 |

Reads become more expensive while group updates avoid work proportional to group membership. The membership is fixed, groups are contiguous, all leases in one group are exactly shared, and invalidated records remain resident. This is the known benefit of shared metadata under correlated lifetimes, not a discovery that independent per-key TTLs can be compressed with no extra assumption.

Very short aggregate phases remain a precision limit. The median shared invalidation time above comes from only 256 invalidations—approximately 449 ns in total. It should be described as a short path observed in this executable, not a universal two-cycle primitive or a stable many-thousand-fold speedup. Logical operation counts are the stronger evidence.

The summaries show medians, while raw cohort ranges still include outliers. Keeping the CSV and ranges available is necessary. Separately timed read/update phases cannot establish a combined workload gain without specifying their frequency and locality. No physical collection occurs in either implementation.

## 9. Supported conclusion and remaining boundaries

The following claims are supported by the strengthened measurements and the reviewed code:

1. A single global conservative minimum provides the same constant-probe no-due rejection as the hierarchy in this sequential API.
2. A hierarchy can reduce due-leaf discovery when the selected subset is sufficiently small; it does not reduce filtering work inside a selected leaf.
3. Globally earlier deadlines incur height-dependent hierarchy updates.
4. Repeated extension of leaf minima can force complete occupied-leaf scans even when no key expires. Both global and hierarchical certificates retain this failure mode.
5. Removing non-required equal-deadline key order removes millions of heap swaps for the tested dense workload; the observed cross-round timing improvement cannot be assigned wholly to that change.
6. Exact shared lifetimes permit per-group rather than per-member updates, with a read/placement tradeoff. Independent singleton lifetimes admit a shorter representation that defeats the apparent general renewal advantage over materialization.

The following stronger claims are not supported:

- A new original storage data structure with a general asymptotic or empirical advantage.
- A general impossibility theorem for space–time unification.
- Worst-case constant-time arbitrary-key lookup or bounded occupancy from the prototype's fixed cell count; its leaves are ordinary unbounded hash tables.
- CPU memory traffic inferred from logical counters, allocated bytes inferred from `HashMap::capacity`, or released memory inferred from resident removal.
- Expiration index peak space inferred from end-of-phase `timer_nodes` or `summary_nodes` after deletion.
- Wall-clock cleanup guarantees, latency percentiles, real application throughput, or a zero-copy borrower lifetime protocol.
- Equivalent full-engine transaction, concurrency, crash recovery, WAL, or durable-acknowledgement performance.

Exact visibility here means explicit logical-time reads reject a finite deadline at `now >= deadline`; complete sweeps remove all expired residents when called. Physical memory safety under outstanding readers and durable state publication are separate obligations absent from these components.

The next research step should be justified by a new hypothesis that survives these counterexamples or by a concrete target workload whose update/read/expiry mix favors a particular surviving mechanism. Further retiming of the same broad claim is not needed to establish this stage's negative results. Any integration experiment must add and independently verify the missing full-engine semantics before describing its performance as equivalent to the production baseline.
