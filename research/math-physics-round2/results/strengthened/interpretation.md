# Strengthened diagnostics: interpretation and falsified claims

Source snapshot: `41f02c6f11450eb2f0b448865396d1c0a88389a8`; implementation
checkpoint: `2bfd684aa4d871c6b8b259167356b5af84f6d2fe`. The binary and measured
source hashes match `../validation-adaptive.json`. Full original samples and
commands are in `raw.jsonl.gz`; complete trial rows and summaries are retained.

All **294 runs**, comprising 98 cases with three repetitions each, completed
with matching cross-control outcome signatures. There are **387,072** retained
foreground latency samples. An independent root recomputation matched the raw
file/CSV hashes, phase sums and every sampled nearest-rank quantile. These checks
establish accounting consistency, not precision of a population tail estimate.

## What the stronger comparator changes

All numbers below are medians from this one shared-host batch. The maintenance
population is 65,536 slots; a run contains five cycles. A complete cycle charges
the mutations/preparation and the requested cleanup, while the separately
recorded reset and initial population are excluded. Units are explicit.

| Control | One due record: cycle µs | All due: cycle ms | All renewed after low certificate: cycle ms |
| --- | ---: | ---: | ---: |
| Scan | 981.977 | 2.328 | 4.125 |
| Flat minimum | 179.080 | 4.424 | 5.302 |
| Binary tree | 2.253 | 20.531 | 21.780 |
| Eager heap | 2.023 | 9.297 | 6.019 |
| Deferred inbox heap | 2.987 | 5.937 | 13.018 |
| Adaptive eager heap | 2.148 | 4.156 | 6.088 |
| Adaptive inbox heap | 3.023 | 4.501 | 7.730 |

The full-precision source and all ranges are in `summary.md` and `trials.csv`.
Do not compare these values directly with another batch as if hardware state,
compiler code layout and scheduling were controlled single factors.

1. **Dense per-item sifting was a weak final comparator.** Giving both heap
   controls linear rebuilding reduces concentrated maintenance in these runs.
   The adaptive controls inspect 69,392 slots on full fallback, exactly
   n+ceil(n/17), including the repeated prefix; the cost was not hidden. The
   linear work proof is independent of these timings.
2. **Deferral is not erased work.** In the stale workload the adaptive inbox
   still performs two refresh phases, with 138,784 recorded slot inspections
   per cycle. Its complete cycle remains costlier than several simpler controls
   in this batch, despite a much cheaper final cleanup than the original inbox.
3. **A tree is workload dependent.** Its sparse traversal avoids a full scan;
   all-key shortening pays ancestor gates and dominates its dense/stale cycle.
   This does not prove a lower bound for every augmented tree.
4. **Root quiet shortcuts have simple precedents.** Flat, tree and exact heaps
   avoid leaf scans when their root excludes expiry. Deferred inbox modes still
   read bitmap words on quiet sweeps. A hierarchical name supplies no uniqueness.
5. **No full-store winner emerged.** The simple scan remains competitive or
   cheaper for the measured complete dense/stale cycles. This is a reason to
   reject universal-win hypotheses, not proof that scans dominate all workloads.

## Hot keys and the limits of sampled tails

At eight workers, a shared hot read has foreground medians roughly 88–118 ns/op
across controls in this batch; the same source's partitioned-shortening cases
range much more widely. Read-hot uses the same protected leaf regardless of the
expiry index, so it cannot establish an expiry-index algorithmic advantage.
Reset-hot mixes shorter and longer deadlines under interleaving, as documented.

Each foreground run retains 2,048 sampled operation times; p99.9 is the third
largest sample. The data show that contention and scheduling affect the observed
samples, but three repetitions and a shared host do not establish a reliable
tail-latency ranking. No steady-state, open-loop arrival or writer/cleaner overlap
claim follows. Do not attribute the difference between two otherwise identical
foreground update modes to bulk rebuilding that runs only after writers stop.

## Claims rejected or still open

- Rejected: C2/C3 are new foundational algorithms; direct earlier sources exist.
- Rejected: foreground coalescing alone proves lower complete lifecycle cost.
- Rejected: a weak per-item heap comparison supports a dense-work advantage
  without also testing known linear rebuilding.
- Unresolved: the best crossover threshold and its boundary cost. This matrix
  deliberately does not sample T versus T+1; no threshold optimality is claimed.
- Unresolved: continuous writer/cleaner interaction, physical CPU costs, actual
  allocated/retired memory, loaded-system tails, resizing, transactions and
  durable publication. The measured fixed-slot component cannot supply them.
- Blocked: formal comparisons under exclusive physical resource ownership.
  Affinity is not isolation; hardware instruction/cycle counters were unavailable.

The next scientific test is the finite-inventory fairness lasso, not another
unmotivated timing sweep. A bounded amount of pending work and continued service
need not imply that each individual old obligation is eventually served.
