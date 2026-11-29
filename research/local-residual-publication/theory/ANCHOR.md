# Publication anchored in the final installed edge

Issue #25, follow-up to `THEORY.md`'s monotone-phase representation. This is
a separate construction. It removes the shared publication counter by
making a real path edge the commit witness. It does not inherit an
unproved multiwriter protocol, dynamic topology, reclamation or durability.

## 1. Finite physical representation

The fixed tree and scalar labels are unchanged. Each edge is one atomic
word containing

```
(base: u16, delta: u16, generation: u16, anchor_edge: u16).
```

The four fields occupy exactly 64 bits. The maximum finite tree has 65,536
vertices, hence at most 65,535 stored edges; their zero-based IDs fit the
anchor field. Nonzero generations range from 1 to 65,535 and never wrap.
One non-cloneable writer retains the last committed generation privately.
There is **no shared `C` word and no allocated per-operation phase record**.

For a tagged word of generation `g` and anchor edge `a`, define its phase

```
chi(g,a) = [generation(W_a) >= g].
```

Its interpreted value is `base + chi(g,a)*delta`. The initial edge words
have generation zero and delta zero, so their arbitrary zero anchor field
is never dereferenced for decoding. As before, `+` is scalar XOR.

## 2. Installation and the commit event

For a nonzero swap `(s,t)`, choose the path edge incident to `t` as anchor
`a`. Compute its ID before the first store. Install every other edge of the
path first, using fresh generation `g`, shared delta, and anchor ID `a`.
Each installation folds the old committed delta into its base:

```
W_e := (old.base+old.delta, delta, g, a).
```

Then install the anchor edge itself with the same tuple form. This final
store is the commit event. Optionally settle the edge incident to `s` after
commit, replacing it with `(base+delta,0,g,a)`. If the path has length one,
both endpoint edges are the anchor and no settlement store is needed.
The next writer operation starts only after this operation's settlement
has finished. No installed generation can be abandoned and reused.

The ordered path installs all non-anchor edges in order. The two-ended
walk can skip the chosen anchor when encountered and install it last.
Deleting an endpoint edge from a union of the two completed endpoint
segments leaves at most two segments, so the partial boundary still has
at most four vertices. The order's construction and any second preflight
walk are charged separately.

## 3. Why an edge generation is a persistent phase witness

Before generation `g`'s anchor store, the anchor still has an older
generation, so `chi(g,a)=0`. At the anchor store, its generation becomes
`g`, so every already installed `g` term becomes committed. The anchor's
own new term also evaluates committed: it points to itself and its
generation equals `g`.

Later stores can only retain the anchor's generation while clearing its
delta, or replace it with a strictly larger generation. Thus once
`chi(g,a)=1`, it remains one. If a later uncommitted operation overwrites
this edge with generation `h>g`, it still certifies that `g` committed:
generation `h` could not begin installation before `g` completed. A later
anchor ID in the anchor edge's own payload is irrelevant to this comparison;
the witness is its persisted generation, not the interpretation of its
own payload or a recursive pointer traversal.

The final anchor installation simultaneously adds delta on every path
edge. Tree incidence therefore changes precisely the endpoint labels.
All earlier installations and the postcommit settlement preserve the old
or new logical vector respectively. Changing an edge that also served as
the anchor of older terms cannot unset those older phases, because its
generation never decreases. This proves interpretation after every
individual atomic store.

## 4. Locally discoverable read

Collect the incident whole words and calculate

```
Q   = affine + sum(base+delta),
G   = maximum observed generation,
rho = sum(delta on words of generation G).
```

All words at the same fresh maximum have the same anchor ID. An installed
generation strictly larger than `h` implies `h` committed, so only the
local maximum's phase remains undecided.

The reader proceeds as follows:

1. If `rho=0`, return the projected `Q` after ordinary validation.
2. If an observed maximum-generation word has delta zero, it is a
   postcommit settlement witness; return `Q` after validation.
3. Otherwise discover the anchor ID from any maximum-generation word.
   If that edge is already in the collected incident footprint, use its
   collected generation: return `Q` when it is at least `G`, otherwise
   return `Q+rho`.
4. If the anchor is not in the footprint, load its atomic word once,
   between the first and validation collections, and apply the same
   generation comparison.
5. Validate all incident whole words; retry on any difference.

An anchor in the incident footprint can certify **either** phase: its old
generation proves the repair has not committed at the common snapshot;
its generation at least `G` proves commitment. Thus it is not merely an
endpoint-specific after-the-fact shortcut. The anchor access is direct from
the sampled word, never a descriptor scan or a recursive phase lookup.

### Linearizability

For the one-vertex tree the queried value is the fixed affine scalar and
there are no edge loads; the read linearizes anywhere in its invocation
interval. The following common-interval proof is for nonempty footprints.

Per-edge full words never repeat: installation uses a fresh generation,
and the optional one settlement changes nonzero delta to zero while
retaining generation and anchor. Successful double collection therefore
gives a common interval in which all incident words coexist.

For a nonlocal anchor load, that load occurs inside this interval. It
observes precisely the relevant phase at that instant; all older local
generations are committed. Linearize there. For a locally collected anchor,
its word participates in the same validated interval, so the phase and
label are correct throughout that interval. Cancellation and zero-delta
witness cases are phase-independent there. Readers paused across any
number of repairs before finite exhaustion either retain a valid common
interval or fail validation. No historical allocation is followed.

The external anchor word need not be revalidated: the reader linearizes at
its one atomic load, while all incident words are unchanged around it.
This is specific to one potentially unresolved local phase. Independent
multiple-writer phases do not inherit the single-load argument.

## 5. One-edge settlement makes all quiescent reads local

After the anchor store, the endpoint `t` sees the anchor in its own incident
footprint, which proves commitment locally. Every internal path vertex
initially has two generation-`g` deltas that cancel. The other endpoint `s`
would need the nonlocal anchor when the path has length greater than one.
Settle only its incident path edge after commit.

This zero-delta maximum witnesses commitment for `s` and its adjacent
internal vertex. All other internal vertices still cancel their two
generation-`g` deltas, and `t` still reads its local anchor. Off-path
vertices are unchanged. Induction from the initial clean state proves:

> After any sequence of completed anchor-and-settlement swaps, every point
> query needs only its incident edge words and their validation loads. It
> performs zero additional anchor loads.

A path of length `L>=1` uses `L` edge installation stores, the last one of
which commits, plus `1` settlement store if `L>1` and `0` if `L=1`.
There is no separate publication store. In the exact grammar of this
decoder and postcommit cleanup, a path of length greater than one leaves
the opposite endpoint with a nonzero maximum coefficient and no local
anchor/zero witness until some observed incident word is changed. The one
chosen settlement is sufficient and necessary to remove that endpoint's
additional load within this family. It is not a universal synchronization
lower bound.

During an active repair, only the partial-boundary vertices can demand an
additional anchor load in a coherent snapshot, and some of those already
observe the anchor locally. Ordered/two-ended bounds of two/four therefore
remain upper bounds, not necessarily tight counts. Rejected staggered
attempts can still perform speculative anchor loads outside this set.

## 6. Complete charged state and limits

- Shared scalar storage: exactly `n-1` 64-bit edge words; no shared status
  word, descriptor array or retired descriptor history.
- Writer-private state: generation, pending guard, endpoints/delta,
  anchor/opposite endpoint edge IDs, traversal frontiers or an ordered
  path buffer, and counters used by the research harness.
- Successful point attempt: `2 degree(v)` incident edge loads, plus zero
  or one additional anchor load; zero query shared stores or RMW.
- Writer edge loads: operand reads and one old-word load for every install
  and settlement, as actually counted by the prototype.
- Extra preflight: find the two endpoint-adjacent path edges before any
  store; the straightforward constant-scratch walk takes `O(L)` steps.
- Fresh generation capacity: 65,535 nonzero operations. Reject exhaustion
  before shared mutation; a paused reader does not authorize tag reuse.
- Reader clone/drop may manipulate an `Arc` reference count; these are not
  the query's zero-RMW path and are not claimed free setup/teardown.

Compared with the counter-based prototype, the anchor trades sixteen bits
of generation capacity for a sixteen-bit direct edge address in the same
atomic width. General parameters satisfy `2w+q+ceil(log2(|E|))<=W`. A wider
counter, larger graph or larger scalar may need another atomic-width
construction. This finite tradeoff must be stated alongside the saved
shared word and store; no infinite-horizon or native-value claim follows.

Zero-delta local witnesses are valid only because settlement occurs after
anchor commitment and zero-delta operations do not install words. A
precommit abort that clears a delta would invalidate that shortcut unless
its physical state is distinguished. The prototype completes a dropped
repair and blocks reuse of a forgotten unfinished writer capability.
This is a scoped recovery/guard rule, not crash or durable recovery.

The next meaningful extension is a parameterized anchor/witness selection
problem for prepared multi-state updates, then a two-writer overlap model
whose physical edge merge and state-dependent transaction semantics are
proved separately. Exact TTL, dynamic topology, native deletion and WAL
ordering remain separate stages.
