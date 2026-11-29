# Sharp finite-horizon recourse and a frontier-local symbolic construction

Issue [#29](https://github.com/nazozero/nazo-state/issues/29).
Fixed parent: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.

These are mathematical results under the model below. The elementary proofs
are the arbitrary-size evidence; `verify_frontier.py` is a separate finite
set/graph oracle. The threshold strategy and lower bound were derived here,
but worldwide priority is **not** asserted. Chain decomposition, connected
incomparability components, and persistent expression trees are established
tools. See the separate source review for comparisons with prior work.

## 1. Model and accounting

Events arrive with stable integer handles `0,1,...`. The order on old events
never changes. Each new event is maximal, and its strict predecessor set is
a downset of the current poset. Every prefix has width at most two. This is
an up-growing presentation; late discovery of an edge between old events is
outside this model.

Two named streams are maintained. A legal assignment is a map
`c:E->{0,1}` whose colour classes are chains of the *actual* dependency order.
Chain order agrees with arrival order. On one arrival, the explicit recourse
is the number of old events whose colour changes. Assigning the new event
does not count. No third stream, imposed new precedence, or future knowledge
is allowed. A complete transition is observed atomically at this mathematical
stage; the results do not establish correctness of intermediate concurrent
physical moves.

The finite horizon `N` bounds the number of arrivals. We ask for the smallest
worst-case per-arrival recourse budget over deterministic online strategies.
Relation discovery, comparisons, physical relocation, certificate retention,
and durable publication are separately charged; a recourse count is not a
running-time or cache-miss bound.

An undirected incomparability graph has an edge between distinct incomparable
events. A two-chain assignment is exactly a proper two-colouring of that graph.
Dilworth's width-two conclusion supplies existence of such a colouring; the
parent already credits the underlying theorem and distinguishes this restricted
stream representation from an unrestricted information bound.

## 2. Structural lemma: an immutable prefix and one changing component

**Lemma 1 (serial components).** Distinct connected components of the
incomparability graph are totally ordered by the poset: for components `C,D`,
either every `c in C` precedes every `d in D`, or conversely.

**Proof.** A vertex `z` outside a component is comparable with every vertex in
it. Along an incomparability edge `u--v`, the direction of comparison with
`z` cannot switch: `u<z<v` or `v<z<u` would make `u,v` comparable. Connectivity
makes the direction uniform. Apply this reasoning in both components. The
resulting component order is total and transitive. Since arrivals respect the
order, every component occupies a contiguous interval of arrival handles. ∎

Let `C` be the last non-singleton component, if any. Everything following it
is a chain `T` of singleton components. In the maintained representation,
`T` is a contiguous interval of arrival handles. Components before `C` form
the sealed prefix.

**Lemma 2 (frontier locality).** A new maximal event `x` can be incomparable
with vertices in at most one old non-singleton component, and that component
must be `C`. If it touches `C`, it is incomparable with *every* vertex of `T`.
All components strictly before `C` remain unchanged forever.

**Proof.** The old vertices incomparable with `x` form an upset `S`: if
`y in S` and `y<z`, then `z<x` would imply `y<x`, while `x<z` is forbidden by
up-growing arrival, so `z in S`. The set `S` is a chain; otherwise two
incomparable vertices of `S`, together with `x`, make an antichain of size
three. If `S` meets a component `D`, it therefore contains every later
component. A later non-singleton component contains an incomparable pair,
contradicting that `S` is a chain. Hence any touched non-singleton component
is the last one, and all later singleton vertices are touched. A singleton
strictly before `C` cannot be touched either, because then all of `C` would
belong to `S`. These statements remain valid at every future insertion. ∎

**Lemma 3 (one touched side).** For either valid two-colouring of a connected
non-singleton component `C`, `S intersect C`, if nonempty, lies in one colour
class. Both colour classes have incomparable maximal elements.

**Proof.** Any valid two-colouring of the extended width-two poset assigns all
neighbors of `x` its opposite colour. Restricted to the connected graph `C`,
it equals the old two-colouring or its global flip. Thus all the old neighbors
have one old colour. If the two chain maxima were comparable, the larger would
be above every vertex in `C`, giving it no incomparability edge and isolating
it, impossible for a non-singleton connected component. ∎

**Discovery interface.** With an exact test for `y<x`, comparing `x` with the
two maxima of `C` determines whether and which side is touched. If `C` is
untouched, `S` is a suffix of `T`; its first position is found by binary search
in a monotone predicate. Thus at most two component comparisons plus
`O(log(|T|+1))` tail comparisons suffice. The cost of each relation test is
not supplied by these lemmas. In the prototype it must be implemented and
measured through actual retained certificates, not granted as a free oracle.

## 3. No constant explicit recourse for unbounded histories

**Theorem 4 (adaptive obstruction).** For every integer `r>=1`, an adaptive
up-growing width-two presentation of `3r+3` events forces more than `r`
old-event reassignments in one step for every strategy using only two streams.

**Construction.** First present a chain `A` of `r` events, then one event `b`
incomparable with all of `A`. The incomparability graph on `B=A union {b}` is
a connected complete bipartite graph with `r+1` vertices. Next present a chain
`T` of `2r+1` events, each above all preceding events. Observe the strategy's
current colouring. Choose as the final event `x` one of the following:

- `x` is above all of `A`, incomparable with `b` and all of `T`; or
- `x` is above `b`, incomparable with all of `A` and all of `T`.

Select the case whose neighbor side in `B` has the colour opposite the
majority colour of `T`. Both presentations are up-growing and width two:
in each case one chain is the neighbor side followed by `T`, and the other
is the remaining base side followed by `x`.

**Proof.** A proper colouring of the connected old graph `B` is unique up to
flipping all `r+1` vertices. In a proper final colouring, all neighbors of `x`
have the same colour. If `B` keeps its orientation, at least `r+1` tail events
must change colour by the majority choice. If `B` changes orientation, its
`r+1` old vertices already exceed the budget, regardless of the tail. This
exhausts all possible final colourings. Earlier proactive recolouring does
not help because the last choice is made from the actual current colouring. ∎

For `r=0`, the parent's four-event presentation gives the sharp obstruction:
two incomparable events, a common successor placed in one stream, and a final
event above the first event in that stream but incomparable with its other
two chain tops. One reassignment repairs it, so this negative control is not
an impossibility of two-chain representations themselves.

This theorem excludes a constant worst-case *event reassignment* budget for
arbitrarily long presentations. It does not exclude a third stream, amortized
bounds, symbolic reassignment of a whole range, or representations using a
different certificate. It is not a lower bound on the number of memory writes.

## 4. A matching complete online strategy

Fix `r>=1`. Let `s=|C|`, with `s=0` if there is no non-singleton component.
Maintain the following tail colouring invariant:

- If `s<=r`, every event in `T` has colour zero.
- If `s>r`, successive events of `T` alternate colours zero and one.

The sealed prefix can have any already valid colours; it will never be
changed. The two colour classes of `C` remain arbitrary valid chains.

For each new event, execute exactly one of the following online operations:

1. **Universal event (`S` empty).** Append `x` to the tail. Give it colour zero
   in the small-component mode, or the next alternating colour in the large
   mode. No old event changes colour.
2. **Touches `C`.** By Lemma 3, the neighbors inside `C` have one colour.
   In the small mode, flip all of `C` if needed so that this colour is zero;
   keep the monochromatic tail unchanged and give `x` colour one. In the large
   mode, change each tail colour to the neighbor-side colour, leave `C`
   unchanged, and give `x` the opposite colour. The new active component is
   `C union T union {x}`; the tail becomes empty.
3. **Touches only a nonempty suffix `U` of `T`.** Change the minority colour
   of `U` to its majority colour (ties may choose zero), and give `x` the
   opposite colour. Seal old `C` and the tail prefix. The new active component
   is `U union {x}`, and the tail becomes empty.

Every action uses only the present prefix. No matching computed from future
events, optimal offline chain cover, or future-dependent tie choice occurs.
When the active-component size changes, the tail is empty; switching between
the two modes never requires retroactively fixing an existing tail.

**Theorem 5 (upper bound).** This strategy changes at most `r` old event
colours on every insertion among the first `3r+2` arrivals.

**Proof of validity.** In case 2, the untouched old chain is below `x`, and
the other chain can be extended by all of `T`, which was above the whole old
component. Lemmas 2–3 therefore give a valid two-chain partition of the new
component. In case 3, `U` is a chain and every vertex of `U` is incomparable
with `x`, so `U | {x}` is valid; its predecessor prefix is strictly below it.
Case 1 and the colouring invariant are immediate. ∎

**Proof of budget.** The small mode changes either no old vertices or exactly
the `s<=r` vertices of `C`. A suffix of its monochromatic tail changes none.
In the large mode, before an insertion under the stated horizon, the number
of old vertices is at most `3r+1`. Since `s>=r+1`, the tail length is at most
`2r`; a sealed prefix can only reduce it further. Case 2 recolours at most
`ceil(|T|/2)<=r` alternating tail vertices. Case 3 recolours at most
`floor(|U|/2)<=r` vertices of an alternating suffix. Case 1 costs zero. ∎

For `r=0`, the same procedure with large-mode tail alternation works through
three events: a non-singleton component needs at least two vertices, so no
subsequent join before the fourth arrival can have a nonempty tail. A first
suffix join starts from the initially monochromatic singleton chain.

**Corollary 6 (exact finite-horizon minimax value).** The least uniform
worst-case explicit event-recourse budget is zero for `N<=3`, and
`floor(N/3)` for every `N>=4`.

For the upper bound choose `r=floor(N/3)` and apply Theorem 5. For the lower
bound, `N=4,5` use the four-event obstruction; for larger `N`, use Theorem 4
with budget `floor(N/3)-1`, whose obstruction arrives by
`3 floor(N/3)<=N`. These are worst-case adaptive-presenter statements.

The strategy's discovery work is not bounded by its recolouring count. A
straight implementation can scan the current graph and recolour explicit
vertices; that remains a correct combinatorial construction but would be an
inappropriate basis for claiming low update latency.

## 5. Escaping the event bound with stable symbolic chain versions

The lower bound directs attention to *what is updated*. Keep stable event
handles and define an immutable chain expression by:

- `Run(lo,hi)`: every handle in the half-open interval `[lo,hi)`;
- `Concat(left,right)`: the concatenation of two existing expressions whose
  event handles and chain orders are strictly increasing across the join.

Every node records its range bounds and child handles; optional lengths are
charged fields. The old expression nodes are never rewritten. Represent the
active component by two expression roots, and the singleton tail by its live
interval. The sealed prefix retains whatever roots/certificates are still
required by its declared historical interface.

The local update rules are:

| New event | New active chains | Tail / sealed prefix |
|---|---|---|
| Above all old events | Unchanged | Extend live tail interval |
| Touches side `i` of active `C` | `Concat(C[i],Run(T))`, `Concat(C[1-i],Run(x))` | Clear tail |
| Touches only tail suffix `U` | `Run(U)`, `Run(x)` | Seal old `C` and tail prefix; clear tail |

Empty concatenands are omitted. `Run(x)` means `[x,x+1)`. Once the touched
side and suffix cut are known, at most four fresh nodes suffice per arrival:
two new runs and two concatenations in the largest case. A tail split is an
interval split, not a traversal or copy of all affected vertices. Root changes
and component bounds are an additional constant number of metadata writes.

**Theorem 7 (local symbolic closure).** Starting from the empty presentation,
these rules always describe valid two-chain partitions of the active component
and a correct serial sealed prefix/tail, for every up-growing width-two
presentation of arbitrary finite length.

**Proof.** Lemmas 2–3 give the exhaustive cases and the chain property of every
join. In the suffix case, all earlier components are below `U` and `x`, so
sealing is sound. Interval contiguity follows from Lemma 1. Induction on
arrivals proves the invariant. ∎

This is a change of representation, **not** a counterexample to Theorem 4:
many events may acquire a different current stream meaning, while their
records and previously published expression versions remain fixed.

### Stable decoding and cost

All expression elements are increasing event handles. Membership of handle
`e` descends one child at each concatenation using the maximum handle of the
left child, then tests the exact run interval. It costs `O(h)` node visits
for expression height `h`; gaps between runs are handled by the final interval
test. A prefix certificate `(root,cut)` denotes exactly those members of the
root whose handles are at most `cut`, with a separate empty-cut encoding.
Its denotation cannot change when later roots are added.

The obvious unbalanced construction has `h=O(n)` in the worst case. It uses
`O(n)` nodes for `n` insertions, before counting independently created
certificates or metadata. Keeping old certificate roots keeps their reachable
nodes; no constant-history or free-reclamation claim follows. A balanced
representation must charge its new nodes and update work separately. Binary
search or rank lookup cannot silently replace these actual node visits.

Stable root denotation proves interpretation only. A valid dependency-ideal
certificate still needs cross-chain dependency checks, and crash recovery
needs the actual immutable node records, input event effects, and a durable
root publication protocol. These obligations are handled separately; neither
event IDs nor expression immutability supplies durability by itself.

## 6. Explicit recourse is also constant amortized for this construction

Assign the live singleton tail conceptually to stream zero. Preserve the two
existing active-component orientations at every symbolic update, exactly as
in Section 5. This is a different policy from the finite-horizon threshold
strategy in Section 4.

**Theorem 8 (one-change lifecycle).** Under the fixed-orientation symbolic
policy, every event changes its conceptual stream at most once over the whole
history, always from zero to one. Total old-event reassignment through `n`
arrivals is at most `max(0,n-3)`. For each `n>=4`, some legal presentation
attains `n-3`, so this bound is sharp for this policy.

**Proof.** A universal arrival enters the singleton tail in stream zero.
Existing active-component vertices keep their stream in an active join. The
old tail is assigned to the touched side: if that side is zero, nothing
changes; if it is one, the whole tail changes from zero to one. In either
case the tail becomes part of the active non-singleton component and can
never return to the singleton tail. A suffix-only join places its old tail
suffix in stream zero, where it already was. The new event enters the other
side. Everything sealed retains its orientation forever. Thus an old-event
change can occur only on the transition from tail to active component, and
at most once for that event.

If no change occurs the bound is immediate. Otherwise, at the first change,
at least two events already belong to a non-singleton component and will
never change, and the distinct new event triggering the change enters that
component directly and will never change either. At least three events of
the whole history are consequently never reassigned. All remaining events
are changed at most once, proving `n-3`.

For attainment, present incomparable `a,b`, obtaining sides zero and one.
Present a universal-above tail of `n-3` events, all assigned to zero, followed
by `x` above `a` and incomparable with `b` and the whole tail. The touched side
is one, so exactly those `n-3` tail events change. The resulting poset still
has width two. ∎

The materialized version may scan and explicitly relabel each changing tail;
the total number of such relabels is linear in the history. Hence the
construction has `O(1)` amortized event-recourse even without symbolic bulk
updates. Its worst single step remains linear, consistent with Theorem 4.
The symbolic version removes those individual mapping writes but does not
remove charged relation discovery, certificate searches, or retained nodes.

This theorem exploits the width-two up-growing structure. A generic result
for incrementally two-colouring arbitrary bipartite graphs cannot be used as
a contradictory lower bound without preserving this restricted input class.
No claim is made that `n-3` is the best cumulative budget achievable by every
online policy; its sharpness here refers only to the fixed-orientation policy.

## 7. Evidence, failures, and next questions

`verify_frontier.py` independently enumerates naturally labelled width-two
posets by all downward-closed predecessor subsets. It reconstructs graph
components and proper two-colourings with set/graph operations, checks the
component/local-chain claims, and executes the threshold strategy. It also
enumerates every old colouring of the adversary's free singleton tail for
small budgets and checks the minimum repair using an independent final graph
bipartition. Exact counts and the source digest are in `verification.json`.
An independent explicit-colour simulation also records every changed event
over each full presentation, rejecting a repeated change or a one-to-zero
change and checking the cumulative `max(0,n-3)` bound.

The finite test does not prove arbitrary `N`; that role belongs to the proofs
above. It does not verify Rust, weak memory, actual storage sync, arbitrary
native payloads, or performance. The parent zero-recourse negative/one-move
positive control remains a separately preserved baseline.

The failed hypothesis is the possibility of maintaining exactly two explicit
streams with an absolute constant event-reassignment budget for arbitrarily
long histories. The supported refinement is a sharp finite-horizon strategy
and a representation that changes a bounded number of expression nodes while
preserving old versions. The nontrivial next problems are relation discovery
through retained certificates, reducing expression depth without excessive
path copies, exact historical query interfaces for reclamation, and scoped
durable publication. A more efficient version must retain those costs rather
than recategorize them as free handle resolution.
