# Next question: evidence and cost of advancing exact expiry horizons

Tracking: <https://github.com/nazozero/nazo-state/issues/13>, linked to parent #4.

## Status and motivation

This is a follow-up research question, not a new algorithm or an originality claim.
The motivating observation from this track is that the coverage variant can
eliminate active-record rereads during dense renewal and still lose to a strong
control because its added update work costs more than the maintenance it removes.
Coupon collection explains the requirements of coverage and its weakness under
skew; it does not explain away a dense case in which coverage already succeeded.
This note contains no new benchmark results or cross-workload performance claim.

## 1. Establish the optimistic cost budget first

For the same operation trace, let:

- U be the number of assignments;
- C be the number of completed certificates;
- R be record inspections displaced relative to the strongest applicable control;
- c_m, c_p, and c_r represent added update work, certificate propagation, and
  displaced record-inspection cost respectively.

A first accounting model is

    added cost = U c_m + C c_p - R c_r.

Within this accounting model, the candidate wins only if this quantity is negative. Zero candidate record
reads does not establish that inequality. Estimate the removable work from the
control, not from a full-scan baseline that the control already avoids.

Before proposing another mechanism, grant it the optimistic assumption that
every relevant control inspection disappears. If even that saving cannot repay
its unavoidable bookkeeping, reject it for that regime. Later evaluation must
charge comparisons, metadata reads/writes, propagation, resets, reconstruction,
and output work; metadata writes alone are not the full update cost. Use ranges
for probe costs when locality differs, rather than assuming every inspection is
an equally expensive cache miss.

## 2. Coverage and epoch age: classical calculations

### Uniform independent assignments

Assume W fixed active slots, an empty coverage mask at epoch start, no membership
changes, and assignments choosing slots independently and uniformly. Let T_W be
the number of assignments required to cover the group. After k distinct slots,
the next assignment discovers a new slot with probability (W-k)/W. Therefore

$$
\mathbb E[T_W]
=\sum_{k=0}^{W-1}\frac{W}{W-k}
=W H_W,\qquad H_W=\sum_{j=1}^{W}\frac1j.
$$

For a positive integer m, inclusion-exclusion gives

$$
\Pr(T_W\le m)=
\sum_{j=0}^{W}(-1)^j\binom Wj
\left(1-\frac jW\right)^m.
$$

The union bound gives

$$
\Pr(T_W>m)\le W e^{-m/W}.
$$

Thus m at least W(log W + log(1/delta)) is sufficient for completion probability
at least 1-delta. Logarithms are natural. These are classical coupon-collector
calculations, not research contributions [R1]. A deterministic pass through all
slots completes in W assignments and must not be modeled as independent sampling.

If one completed epoch displaces one W-record repair scan, uniform reporting
pays about W H_W update charges for that saving. In this particular cost model,
saved inspections per assignment are about 1/H_W. This is a conditional budget,
not a universal bound on all possible query schedules.

### Freshness of the historical minimum

Under a Poisson group arrival process of rate lambda with uniform independent
slot selection, thinning yields independent slot rates lambda/W:

$$
\Pr(\text{coverage within }\Delta)
=\left(1-e^{-\lambda\Delta/W}\right)^W.
$$

Now additionally assume every assignment uses a fixed TTL tau, so an event at
time s assigns deadline s+tau, with a monotone clock. The epoch minimum is

$$
E=s_{\mathrm{first}}+\tau.
$$

At epoch completion it is already due if

$$
s_{\mathrm{last}}-s_{\mathrm{first}}\ge\tau.
$$

Coverage within tau of reset is sufficient for freshness, though not necessary
because the first event may arrive after reset. The characteristic uniform
renewal-density scale is lambda*tau around W log W. This is a model-dependent
scale, not a deterministic success guarantee. With varying TTLs, inspect the
actual condition that every contributing assignment exceeds the cleanup
threshold; a historical short deadline can spoil an otherwise complete epoch.

### Nonuniform activity and cold slots

For independent slot probabilities p_i,

$$
\mathbb E[\text{uncovered slots after }m]
=\sum_{i=1}^{W}(1-p_i)^m.
$$

Writing p_min for the smallest positive required-slot probability,

$$
\Pr(T_W\le m)\le1-(1-p_{\min})^m,\qquad
\mathbb E[T_W]\ge1/p_{\min}.
$$

A required slot with probability zero prevents update-only completion forever.
This can happen even when its unchanged deadline is safely distant: activity
coverage and deadline safety are different predicates. Nonuniform coupon
collection is established literature [R2]. Correlated arrivals, partial groups,
deletion, and slot reuse require separate models.

## 3. A fixed horizon already avoids unnecessary cold-slot reports

For a fixed future horizon H, initialize the exact count

$$
c_H=\#\{i:d_i\le H\}.
$$

An assignment with old and new deadlines updates it by

$$
c_H\leftarrow c_H-\mathbf1[d_{\mathrm{old}}\le H]
                  +\mathbf1[d_{\mathrm{new}}\le H].
$$

When c_H is zero, every slot is safe through H without any report from an
unchanged slot already beyond H. This is ordinary incremental COUNT(predicate),
not a new data structure. Incremental aggregate maintenance is well established
[R3, R4].

Initialization requires information about the records and must be charged.
The update model must explicitly provide the old deadline, or charge its read.
Changing H to H' is not free: c_H does not identify or count deadlines in
(H,H']. A nonzero count also does not enumerate expired records; exact output
still needs a suitable traversal or fallback. Coherent publication with record
updates is required if concurrency is introduced.

## 4. Precedents that constrain any originality claim

- **Cached minimum, multiplicity, and next competitor.** If the current minimum
  class is known and m2 bounds every other slot, extending that class beyond m2
  permits raising the group bound without touching other records. Keeping an
  extreme and a strict second extreme to avoid descent is explicit in the
  originator's segment-tree-beats description [R5]. Its range-update complexity
  does not automatically apply to arbitrary TTL assignments.
- **Segment/tournament summaries and batched repair.** These retain evidence
  about unaffected subsets. LaB-PQ gives a published batch-update and threshold-
  extraction formulation with shared-path work analysis [R6].
- **Incremental minimum maintenance.** Detecting loss of an extremum and
  recomputing the affected aggregate is established database practice [R4].
- **Local certificates for global thresholds.** Distributed monitoring studies
  sufficient local conditions that collectively imply a global predicate,
  including composable safe zones [R7]. This is a conceptual precedent, not an
  exact embedded-timer implementation.

Neither a second minimum, a threshold counter, a bitmap, nor their composition
should be presented as substantive originality without a distinguishing result.
The negative experiment proves no global impossibility and establishes no
previously open problem.

## 5. Sharply scoped next question

**With a fixed metadata budget per group, what tradeoff between update work and
record inspections is attainable when advancing an exact expiry horizon, and
can evidence restricted to unresolved low-deadline records beat the strongest
existing controls in total cost?**

Start with W fixed slots, word-sized deadlines, monotone query thresholds, and
a declared budget S of auxiliary machine words. Declare whether updates supply
old deadlines and whether the first model permits only extensions. If a theorem
covers extensions, arbitrary shortening must retain a correct, fully charged
invalidation or fallback path before claiming equivalent engine semantics.
Do not hide a full ordered index in uncounted per-record metadata.

The distinction to investigate is evidence about deadline slack versus evidence
of recent activity. For a proposed horizon, a record with a valid lower bound
already above it needs no new evidence. A record lacking such evidence may still
block certification. Which information can remain compact as horizons advance
is the question; no new data-structure design is assumed.

### Falsifiable next actions

1. Specify the operation/evidence model and cost units. Include exact output,
   initialization, auxiliary space, and all update work.
2. Derive the optimistic saving budget in Section 1 from the existing control's
   work. Stop if that budget cannot repay the minimum proposed maintenance cost.
3. Analyze known sufficient-statistic controls first: one fixed-horizon count,
   cached order statistics, and group/tournament summaries. Explicitly locate
   where each must acquire new information as the horizon advances.
4. Seek a workload-dependent bound in terms of unresolved deadline evidence,
   then construct adversarial traces with cold safe slots, repeated minima,
   changing horizons, and shortening. Restrict any lower bound to its declared
   information model; do not generalize it to all exact stores.
5. Only if a distinguishable advantage survives this analysis, implement the
   smallest candidate and compare total cost with the strongest controls.
   If it merely reproduces a known mechanism or loses its optimistic budget,
   record that falsification and choose another question.

## Primary sources

- **[R1]** P. Erdos and A. Renyi, *On a Classical Problem of Probability Theory*
  (1961): https://www.renyi.hu/~p_erdos/1961-09.pdf
- **[R2]** P. Flajolet, D. Gardy, and L. Thimonier, *Birthday Paradox, Coupon
  Collectors, Caching Algorithms and Self-Organizing Search* (1992), author copy:
  https://danielegardy.github.io/SourcesPubli/FlajoletGardyThimonier_DAMIN.pdf
- **[R3]** R. Ramakrishnan, K. A. Ross, D. Srivastava, and S. Sudarshan,
  *Efficient Incremental Evaluation of Queries with Aggregation* (1994), Section 2:
  https://www.cse.iitb.ac.in/~sudarsha/Pubs-dir/aggregate-eval-jicslp94.pdf
- **[R4]** Yugo Nagata, PostgreSQL incremental-view-maintenance implementation
  discussion (2023), including extremum recomputation:
  https://www.postgresql.org/message-id/20230628170604.505955118ac2f91abd554f13@sraoss.co.jp
- **[R5]** Ji Ruyi (jiry_2), *A Simple Introduction to Segment Tree Beats*,
  originator's description, especially the strict-second-extreme condition:
  https://codeforces.com/blog/entry/57319
- **[R6]** X. Dong, Y. Gu, Y. Sun, and Y. Zhang, *Efficient Stepping Algorithms
  and Implementations for Parallel Shortest Paths*, SPAA 2021, Section 4.2:
  https://www.cs.ucr.edu/~ygu/papers/SPAA21/stepping.pdf
- **[R7]** M. Garofalakis and V. Samoladas, *Distributed Query Monitoring through
  Convex Analysis: Towards Composable Safe Zones*, ICDT 2017:
  https://drops.dagstuhl.de/entities/document/10.4230/LIPIcs.ICDT.2017.14
