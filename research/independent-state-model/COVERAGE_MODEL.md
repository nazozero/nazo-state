# Candidate: raising group bounds from complete update coverage

This is the premeasurement model and hypothesis record. Subsequent validation
and measurements are in `ROUND1.md` and `ROUND2.md`; the current candidate is
rejected as a demonstrated performance breakthrough. Substantial originality
is **not established**. See the strong
distributed-snapshot and RCU antecedents below. This candidate arose after the
record-only-update counterexample; it deliberately pays extra metadata writes
to remove some later negative-result scans.

## Representation

Divide the fixed slot universe into groups of at most W=64. Maintain:

- A group lower bound l <= min of its current finite deadlines.
- A bitmap A of currently active (finite-deadline) slots.
- A bitmap S of slots assigned since the group's latest certification/reset.
- m, the minimum of ALL deadlines assigned during that epoch, initially infinity.
- A tournament over group lower bounds, with exact internal minima.

For an assignment of slot i to d, write the actual deadline, update A, add i to
S, set m=min(m,d), and lower l to min(l,d). If A is empty, l becomes infinity.
Otherwise, if `(S & A) == A`, set l=m. After either completion reset S=0 and
m=infinity. Any changed l is propagated eagerly up the group tournament.

At cleanup time t, prune group bounds >t. A due group scans its at most W actual
records, removes exactly those due, recomputes l and A, and resets its epoch.
It then repairs the group tournament. No timer event list is appended.

## Why raising l is safe

At certification, each currently active slot i belongs to S. Its latest finite
assignment occurred in the current epoch: a slot active before the epoch still
needs a report; a slot activated during the epoch reports as part of activation.
That latest assignment contributes to the historical minimum m. Hence

    m <= d_i   for every currently active i.

Raising the old early bound to m therefore preserves the lower-bound invariant.
An overwritten or deleted assignment can make m EARLIER than the true minimum,
but cannot make it late. Assignments after certification either leave the bound
safe or lower it immediately. Cleanup uses actual deadlines before emitting a
slot. Induction establishes exact threshold collection for arbitrary assignment,
deletion, reuse, extension and shortening sequences under external serialization.

## What this proves, and what it does not

If every active slot is covered in an epoch and EVERY assignment contributing
to m exceeds a future cleanup threshold t, then the group can certify l>t
without rereading the records. This escapes the restricted record-only-update
lower bound because the updates now change observable summary metadata.

Full coverage alone is insufficient: for two slots, assignments A=1, A=100,
B=100 produce m=1 even though both current deadlines are 100. A cleanup at 2
may still scan the group. Duplicate reports cannot be counted as distinct slots.
Equal bitmap population counts also do not imply coverage when active identities
change. These are explicit test cases.

For a fixed active set of a slots, a successful nonempty completion requires at
least a distinct assignments since reset. Its O(log G) tournament propagation
is amortized over those a assignments, where G=ceil(n/W). For full groups this
is O(log G/W) per assignment in addition to constant group metadata work.
Arbitrary shortening may independently require O(log G) propagation. With one
active slot per group, every extension can complete an epoch: the worst-case
extension cost is O(log G), NOT unconditional O(1). A hot subset may never cover
its group, and maintenance/reset frequency can prevent completion entirely.

Fixed-width masks plus epoch minimum use O(G) metadata. This prototype stores
24 bytes of coverage state per group plus an 8-byte-per-node group tournament;
allocated payload is reported exactly by the code, including power-of-two
padding. This excludes record storage and all state-engine costs.

## Published antecedents and novelty gate

- [Tree RCU's official design](https://www.kernel.org/doc/html/latest/RCU/Design/Memory-Ordering/Tree-RCU-Memory-Ordering.html)
  uses per-group masks to establish that all expected participants have reported
  an epoch transition and propagates completion through a hierarchy. The bitmap
  completion/aggregation pattern is established.
- [Mattern, 1993, Efficient Algorithms for Distributed Snapshots and Global
  Virtual Time Approximation](https://vs.inf.ethz.ch/publ/papers/snapshot_gvt.pdf),
  section 7, derives a time lower bound from the minimum over a historical
  superset after proving older contributions have disappeared. This is a close
  mathematical antecedent of the historical-minimum argument.
- HAProxy's deferred timer keys and LaB-PQ's tournament batching are already
  documented in `PRIOR_ART.md`.

No exact timer implementation with every detail above was found in the current
primary-source search. That is not evidence of substantive novelty. The current
classification is an independently derived specialization/composition with an
unproven performance benefit. A useful timing result alone does not promote it
to a new scientific algorithm.

## Pre-measurement hypotheses and ablation

- C1: dense monotone renewal can yield zero actual-record reads in active
  cleanup after coverage completes. Verify with deterministic counters.
- C2: the extra update metadata costs less than the avoided cleanup work for
  some realistic renewal/maintenance ratios. Measure total active work and a
  separate eventual drain, not only cleanup latency.
- C3: coverage improves over the SAME group tournament without coverage.
  `BlockTree` is the essential ablation; comparing only to a per-record tree
  confounds grouping, layout and coverage.
- C4: gains persist with scattered updates, partial groups and transient early
  assignments. Use these as falsifiers; a dense ordered-update win is not enough.

Do not change the baseline engine unless a useful effect survives validation,
strong controls and a full semantic integration argument. The user requested
substantial originality, not deployment of a known mechanism with a new name.
