# Independent audit of the sharp finite-horizon recourse theorem

Issue #29; this review uses no implementation from `math/`.
The statement and strategy were communicated by the mathematical subtask;
the reasoning and checker here were written separately. This is internal
independent scrutiny, not external peer review or proof-kernel verification.

## Verdict and precise statement

The argument is valid in the following model. Events arrive as new maximal
points of a poset, every prefix has width at most two, all comparisons with
the arriving point are supplied, and old comparisons never change. Immediately
after each arrival, every event has one of two fixed-named stream colors and
each color class is a chain. An old event changing color costs one unit of
recourse. No time, memory-access or durable-log cost is identified with that
unit. The strategy can inspect the whole presented poset if needed.

For an integer `r >= 1`, every input of at most `3r+2` events can be handled
online with at most `r` old-event color changes per arrival. Some adaptive
input of `3r+3` events forces at least `r+1` changes. Budget zero succeeds
through three events and fails at four. Thus, for a known horizon `N >= 4`,
the optimal worst-arrival budget is `floor(N/3)`; for `N <= 3` it is zero.

The exact horizon is a mathematical result within this model. It is not an
unbounded-lifetime constant-recourse guarantee or a cost bound for implicitly
represented colors.

## 1. Structural premise independently checked

Let `D` be the strict predecessor ideal of the new maximal point `x` and
`S=P\D` its old incomparable set. The width stays at most two exactly when
`S` is a chain: any incomparable pair in `S` would form a three-antichain
with `x`, and any new three-antichain must have that form.

The incomparability components of a poset occur in a serial order. In an
up-growing presentation they occupy contiguous arrival intervals: to present
a member of a later component, every member of an earlier component must
already have arrived. Let `C` be the last component with more than one member
and `T` the singleton chain after it. Since `S` is an upset, touching a
component before `C` would put an incomparable pair of `C` in `S`. Therefore
`S` is confined to `C` and `T`. If it touches `C`, it contains all of `T`;
otherwise it is a suffix of `T`.

Neighbors inside `C` belong to a single side of its bipartition. This follows
because adding `x` preserves a connected bipartite incomparability graph and
its old connected bipartition is unique up to reversal. The serial-component
and rigidity ingredients are credited to Felsner in `PRIOR_ART.md`.

## 2. Upper bound: the mode-change issue is resolved

Write `s=|C|` (zero if no such component). The policy maintains a monochrome
tail of color zero when `s <= r`, and an alternating tail when `s > r`.
Universal-above arrivals append to that tail and recolor nothing.

If a new point touches `C`, all of the tail joins the new component. In the
small-component mode, reverse all of `C` if necessary so its touched side
has color zero. This costs at most `s <= r`; the monochrome tail already
matches it. In the large-component mode, retain `C`'s orientation and change
only tail colors disagreeing with the touched side. Before the final allowed
arrival there are at most `3r+1` old events, and `s >= r+1`, hence `|T| <= 2r`.
An alternating tail has at most `ceil(|T|/2) <= r` disagreeing colors.

If the new point touches only a suffix of the tail, recolor that suffix to
its majority color and give the new point the opposite color. A monochrome
tail costs zero. An alternating tail costs at most half the suffix length;
the same `|T| <= 2r` bound applies. The preceding component and tail prefix
become permanently sealed; the suffix and new point form the new last
nontrivial component.

Crucially, every operation that changes `s` leaves the new tail empty.
Therefore switching between monochrome and alternating modes never creates
an uncharged mass recoloring of an existing tail. This was the main apparent
gap to check. There is no gap once the suffix structure is stated.

## 3. Lower bound survives arbitrary earlier recoloring

For `r >= 1`, present a chain `A` of length `r` and an event `b` incomparable
with every member of `A`. This rigid component has size `r+1`. Next present
a chain `T` of `2r+1` events above the entire component. At this point the
algorithm may have used any allowed earlier recolorings; examine its current
valid assignment. At least `r+1` tail events have one color, say `q`.

The last arrival `x` is above the base side colored `q` and incomparable
with the opposite side and all of `T`. The predecessor set is an ideal, the
incomparable old set is a chain, and every prefix remains width two.

In any final valid two-coloring, either the base component keeps its old
orientation, requiring all the at least `r+1` tail events colored `q` to
change, or the base orientation reverses, changing all its `r+1` events.
There is no third bipartition. This argument depends only on the assignment
at the last arrival, so arbitrary legal preparation during earlier steps
does not escape it. Total events: `(r+1)+(2r+1)+1=3r+3`.

## 4. Independently executable finite evidence

Command from repository root:

```bash
timeout 55s python3 research/dependency-frontier/sources/independent_recourse.py
```

The checker enumerates incoming predecessor ideals using direct set tests and
requires the complement to be a chain. It enumerates legal colorings by BFS
of the independently derived incomparability graph. Its minimax recurrence
quantifies over **every** legal next ideal and **some** allowed response;
it does not use future knowledge or substitute offline coloring for a strategy.
Color-name reversal is used only as a game-state symmetry.

Exact minimax outcomes:

| Horizon | Per-arrival budget | Online strategy exists |
|---:|---:|---|
| 3 | 0 | Yes |
| 4 | 0 | No |
| 5 | 1 | Yes |
| 6 | 1 | No |
| 6 | 2 | Yes |

Separately, a direct implementation of the candidate policy is checked
against every legal naturally labelled width-two poset through `N=5,r=1`
and `N=8,r=2`. It checks the interval and active-suffix premises as assertions,
every same-color comparability, and the recourse count on every transition.
The retained receipt is `independent-recourse-results.json`.

The finite checks support the argument; they do not replace its arbitrary-r
proof. No hardware performance result is inferred from their execution time.

## 5. Originality and transfer limits

General incremental bipartite graphs already have explicit recoloring lower
bounds and implicit representations (Kashyop et al., Section 3). Felsner
already supplies width-two component rigidity. This exact finite-horizon
statement was independently derived and checked in #29, but this bounded
literature pass does not establish whether the precise formula has appeared
elsewhere. The result should be described accordingly.

Its useful implication is precise: a fixed worst-step semantic-recourse
budget cannot maintain two concrete streams for arbitrary lifetime even at
width two. This motivates changing the representation or accepting more
streams; it does not establish that a new representation is efficient.
Immutable expressions may reduce physical writes while representing many
semantic changes. Existing certificates must retain their original
interpretation, and the full query, history and crash costs remain separate.
