# Count-only evidence cannot certify an arbitrary later expiry horizon

## Status

This is an elementary consequence of the indistinguishability argument already
recorded in [LIMITS.md, Section 5](LIMITS.md). It is the first narrow theory step
for linked issue #13, following [NEXT_QUESTION.md](NEXT_QUESTION.md).
NEXT_QUESTION.md (the problem statement) was preserved in checkpoint
2c3ea0cba241b79029218a9138df04b04d465b12.
It is not a new-theorem claim or a lower bound for general expiry indexes.

## 1. Exact model and premises

Fix a group of W >= 1 active slots. Slot i contains its actual deadline d_i.
At threshold t, the required answer is exactly

$$
X(t)=\{i:d_i\le t\}.
$$

The only persistent, data-dependent group evidence available to cleanup is

$$
(H,c_H),\qquad c_H=\#\{i:d_i\le H\}.
$$

H is a fixed old horizon. It is not a free encoding field or a promise that
reveals additional facts about the deadlines. The algorithm must handle every
deadline vector consistent with this count at that H. W and stable slot
identities are known. A later query supplies H' > H; H' was not available for
constructing a separate certificate during earlier updates.

One record probe reveals one slot's deadline. Cleanup may choose probes
adaptively and may retain information acquired during the current query.
There are no concurrent changes during the query; this is already a valid
execution that any more general concurrent algorithm must handle.

Explicit exclusions:

- No richer group summaries: minima, next minima, histograms, threshold counts
  at other horizons, or retained samples.
- No full ordered index, deadline-dependent slot layout, or hidden per-record
  rank, membership, epoch, or witness metadata.
- No update log, retained update transcript, caller-supplied coverage fact, or
  other history carrying deadline evidence.
- No horizon-specific certificate for a future threshold known in advance.
- No additional workload invariant restricting the possible deadlines.

Other record fields are identical across the states used below. Random bits
are independent of the deadlines and do not encode earlier observations.
Assume the deadline domain contains values a and z satisfying

$$
H<a\le H'<z.
$$

This condition excludes degenerate horizons with no possible safe deadline.
Because H' > H, c_H > 0 already implies a nonempty answer at H'. The interesting
zero-output case is c_H = 0.

## 2. Minimal same-summary, different-answer pair

One slot suffices:

| State | Actual deadline | Old summary | Answer at H' |
| --- | --- | --- | --- |
| A | a | (H, 0) | {1} |
| Z | z | (H, 0) | empty |

Both deadlines exceed H, but only a is at or before H'. For example, take
H=0, a=H'=1, and z=2. The count-only summary cannot distinguish these states.
At least one record probe is necessary to certify the empty answer in state Z.

## 3. Scoped worst-case zero-output probe bound

Let D_0 be the all-z vector. It has c_H=0 and X(H') empty.
For each slot j, define D_j by changing only slot j from z to a.
Every D_j still has c_H=0, but X(H')={j}.

### Deterministic algorithms

Run any exact algorithm on D_0. Suppose it returns the empty answer without
probing some slot j. Run it on D_j instead. The initial summary, query,
non-deadline fields, and every probed deadline are identical. By induction,
its adaptive decisions and complete observed transcript are identical.
It therefore returns the same empty answer, which is incorrect on D_j.

Consequently, on D_0 every correct terminating algorithm probes all W distinct
slots. Repeated probes cannot reduce this requirement.

### Arbitrary exact zero-error randomized algorithms

Assume almost-sure termination and an exact answer with probability one.
Couple executions on D_0 and D_j using the same random tape. If an execution
on D_0 returns empty without probing j, the coupled execution on D_j follows
the same transcript and makes an error. Therefore the event of returning
empty on D_0 without probing j has probability zero.

There are only W such events. Their finite union also has probability zero.
Thus the algorithm probes every slot on D_0 almost surely, and its expected
number of record probes is at least W.

The resulting bound is Omega(W) despite output size zero. A full scan uses W
probes, so the restricted worst-case probe complexity is Theta(W). If one
physical probe can reveal B deadlines, the analogous construction requires
enough probes to cover all W slots, at least ceiling(W/B); it does not imply W
cache misses, W instructions, or a wall-clock performance bound.

## 4. Relationship to the existing record-only-update argument

Initialize every deadline to a, with H<a. Extend selected slots from a to z.
Both old and new values exceed H, so every such update leaves c_H equal to zero.

The two histories "extend every slot" and "extend every slot except j" therefore
produce D_0 and D_j with identical persistent group evidence. Cleanup at
H' applies exactly the argument in LIMITS.md, Section 5.

The count may be maintained correctly on every update, but these particular
extensions convey no information through it. Within this family, its effect is
the same as record-only updating. This observation adds a concrete scope
restriction to the next research question; it does not add an independent
lower-bound technique.

It does not say that c_H is useless at H, that all later queries must scan,
or that every constant-cost update scheme incurs this bound. Richer evidence
changes the premises.

## 5. Why a generic b-bit argument is insufficient

A space-only claim that every small summary forces many zero-output probes
would be false. Let the deadline universe have U possible values and retain
the exact minimum

$$
m=\min_i d_i.
$$

This needs ceiling(log2 U) bits, hence one machine word when deadlines fit one
word. For any query threshold t:

- If m>t, return the empty answer without probing any record.
- Otherwise, scan the records to enumerate the exact nonempty answer.

Every zero-output query takes zero record probes, including thresholds not
known in advance. The summary is small and no full ordered index is required.
It is excluded from the count-only lemma because it is richer evidence.
At one fixed threshold, even the single predicate bit "some deadline is at or
before this threshold" suffices to distinguish empty from nonempty states.

The exact minimum can be expensive to maintain: after its witness increases,
an implementation without more evidence can rescan the records. That cost is
permitted in this counterexample, whose sole purpose is to refute a query-probe
lower bound based only on summary size.

Generic pigeonhole arguments about storing every deadline or every possible
expired subset mainly restate the information needed for those stronger
answers. They do not establish the zero-output probe bound sought here, or the
cost of maintaining a useful summary under updates. The count-only result uses
the meaning of c_H, not merely its bit length.

## 6. What remains unresolved in this track

The next question is the update-maintenance tradeoff already posed in
NEXT_QUESTION.md: under a declared fixed metadata budget, can useful evidence
for later horizons be maintained cheaply enough that its total update,
reconstruction, query, and output cost beats the strongest existing controls?

Any further bound must specify deadline width, permitted update operations,
whether old deadlines are supplied, initialization cost, and the cost model
for metadata accesses and record probes. It must charge maintaining an exact
minimum or partial certificate, rather than treating that information as free.
Conversely, it must allow already available valid evidence to exclude cold safe
records.

Before implementation, apply the optimistic saved-work budget in
NEXT_QUESTION.md. Then compare known threshold-count, cached-order-statistic,
and tournament-summary mechanisms. This elementary count-only obstruction
does not establish a general impossibility, a new open problem, or the novelty
of any proposed solution.
