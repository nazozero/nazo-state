# Round 2: the coverage-specific performance claim did not survive

**Decision:** reject this implementation as an established original performance
breakthrough. The sole favorable round1 cell is beaten by a simpler occupancy
control, and the candidate loses all three predeclared confirmation comparisons.
Do not integrate it into the state engine. This rejects a particular claim under
the measured conditions; it does not prove every possible coverage specialization
or every unmeasured workload inferior.

## Executed, reproducible confirmation

- Source: `2c3ea0cba241b79029218a9138df04b04d465b12`, clean recorded worktree.
- Fixed before timing: `CONFIRMATION_PLAN.md`, pushed and issue #4 updated.
- Rust 1.100.0, release/thin LTO, no extra target-native flags; allowed logical
  CPU 4. CPU 2 was used in round1. Physical-core exclusivity is not known.
- 1,048,576 slots; 11 variants; 3 specified scenarios; 11 balanced repetitions:
  **363 retained timed rows**, with 33 deterministic work rows.
- Exact set/state validation, timed count/digest checks, and mandatory final
  drainage passed. No repetition or scenario was removed. Total runner wall
  time including reference checking and warmup was about 51.5 seconds.
- Adding enum variants may change compiler optimization; comparisons below are
  within this binary, not causal claims from changes in absolute cross-round time.
- CSV files retain the standard CRLF terminators emitted by Python's CSV writer;
  recorded byte hashes are preserved. Git whitespace checking uses
  `-c core.whitespace=blank-at-eol,blank-at-eof,space-before-tab,cr-at-eol`
  for the data checkpoint, so CRLF is recognized as a line terminator.

Evidence: [per-run timings](results/round2/timings.csv),
[deterministic work](results/round2/work.csv),
[environment, commands and hashes](results/round2/environment.json),
[complete recomputed tables](results/round2/summary.md),
[independent review](ROUND2_REVIEW.md).

## Main result

All times are median milliseconds. Active time includes every requested update
and collection. Lifecycle is each run's active plus final-drain time, then median.

| Scenario | Strongest measured active control | Control active | Coverage active | Coverage/control | Strongest lifecycle control | Control lifecycle | Coverage lifecycle | Coverage/control |
|---|---|---:|---:|---:|---|---:|---:|---:|
| Sparse occupancy | OccupancyTree | 12.099766 | 14.336686 | 1.185 | OccupancyTree | 13.771469 | 16.805847 | 1.220 |
| Dense renewal | Scan | 11.920517 | 15.786090 | 1.324 | Scan | 16.148389 | 24.583262 | 1.522 |
| Hot renewal | LazyTree | 12.806582 | 17.897635 | 1.398 | BlockTree | 19.325952 | 26.678381 | 1.380 |

This is descriptive measured comparison, not a statistical or universal optimality
proof. Coverage's sparse-occupancy active MAD/median is 12.936%, versus 8.190%
for OccupancyTree; ranges overlap (11.326–17.565 and 9.634–17.465 ms respectively).
The data justify withholding a coverage advantage, not declaring a stable
18.5% slowdown on all hardware.

## Which stronger control resolved the exception?

The finite-only heap by itself did **not** remove coverage's observed advantage:
ActiveHeap takes 19.847339 ms active and 20.262766 ms including drain in sparse
occupancy, versus coverage's 14.336686 and 16.805847 ms. It retains 8,650,752
metadata bytes because inverse positions still cover every allocated slot.
Do not claim that reducing inactive heap nodes explains the whole result.

The occupancy-only tree is the decisive ablation. One live timer per group makes
the current group minimum equal to that timer's deadline; neither a seen bitmap
nor historical assignment minimum is needed. Both occupancy and coverage have
zero active actual-record reads. Occupancy performs fewer logical summary events
and uses less metadata:

| Sparse-occupancy quantity | CoverageTree | OccupancyTree |
|---|---:|---:|
| Actual-record reads | 0 | 0 |
| Logical summary reads | 11,534,016 | 8,388,288 |
| Logical summary writes | 7,339,968 | 3,145,664 |
| Allocated metadata payload bytes | 655,360 | 393,216 |
| Active assignments | 1,048,576 | 1,048,576 |
| Active collections | 64 | 64 |
| Active expirations | 0 | 0 |
| Final-drain expirations | 16,384 | 16,384 |

Logical counters are not hardware traffic or equal-byte events. They establish
which bookkeeping is present, not which cache or instruction caused a timing
difference. All variants retain the same actual-deadline storage, and reported
metadata excludes allocator headers, trace fixtures and complete engine costs.

## The read-elimination lemma remains true

For dense renewal, coverage reads zero actual deadlines during the active phase;
BlockTree reads 3,145,728. Coverage nevertheless takes 15.786090 ms versus
BlockTree's 12.997602 ms, a 1.215 ratio. Scan is still faster at 11.920517 ms.
In hot renewal, coverage completes no epoch and reads the same 4,096 actual
deadlines as BlockTree, while taking 1.293 times its active time.

Thus the structural lemma was correct. The missing step was a favorable total
cost inequality. Eliminating work from cleanup does not make extra work on every
update free. See `COST_BUDGET.md` for the explicitly optimistic accounting gate
used before the next hypothesis.

## Hypothesis disposition across this study

| Claim | Evidence-supported disposition |
|---|---|
| H1: deferred extension reduces foreground metadata repair | Structurally true for the modeled lazy controls; total performance remains workload dependent and deferred work is charged. |
| H2: shared paths help dense stale repair against repeated lazy-heap pops | Observed: round1 dense n=1,048,576 LazyTree 46.354 ms versus LazyHeap 524.796 ms. AdaptiveHeap narrows it to 51.823 ms, and Scan wins at 12.051 ms. No originality or global superiority follows. |
| H3: sparse traversal can repay its metadata | Observed in scoped sparse/clustered traces; locality changes rankings. Short sparse traces are clock-sensitive and must include final drainage. |
| H4: one tested representation wins across all cases | Falsified by measured ranking changes. |
| C1: full fresh update coverage can eliminate active rereads | Proved under the declared model and confirmed by exact logical counts. |
| C2: added coverage work pays against strong controls | Not established by these experiments; all three targeted comparisons favor a control. No claim about all possible workloads. |
| C3: coverage improves on identical group geometry | It can beat bare BlockTree in low occupancy, but a cheaper occupancy-only specialization beats it. Dense renewal loses to BlockTree. |
| C4: coverage gains survive hot subsets, poisoned histories and cold anchors | Not supported; explicit adversaries retain scanning work or prevent certification. |

## Scientific scope and next action

Across the two rounds there are **3,036 timed aggregate observations**, not
3,036 independent deployments or complete-engine measurements. The common model
is fixed slots, externally serialized exact deadline operations. Native borrowed
values, arbitrary keys, transactions, wall-clock admission and synchronous
durability remain outside the lab. Baseline engine code is unchanged.

Published history also prevents a substantial originality claim: deferred timer
keys, shared tournament repair, bitmap epoch completion and historical-superset
minima have clear antecedents (`PRIOR_ART.md`, `COVERAGE_MODEL.md`). The investigation
provides a falsified candidate and reusable boundaries; it does not deliver the
original objective yet. Wheels and integer tries remain unmeasured, so even the
strongest measured controls are not claimed globally optimal.

Research remains open through parent issue #4 and follow-up issue #13. The next
question concerns compact evidence about unresolved low deadlines as the expiry
horizon advances. `NEXT_QUESTION.md` states the cost and prior-art gate;
`HORIZON_LIMIT.md` rejects a naive old-horizon count as sufficient evidence for a
new horizon without overstating a universal lower bound. Reconsider a different
cost center if the optimistic saving budget cannot repay unavoidable maintenance.
