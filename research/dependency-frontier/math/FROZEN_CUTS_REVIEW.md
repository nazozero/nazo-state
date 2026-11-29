# Independent proof review: deferred prefix certificates and permanent cuts

This reviews the proposed replacement for the unbalanced expression roots.
It is a mathematical design review; the corresponding Rust implementation
must be checked independently. The arrival model and fixed-orientation rule
are those of `RESULTS.md`, including complete declared parent edges and width
at most two at every prefix.

## 1. The representation invariant

Let `n` be the number of arrived events and `F` the finalized-prefix length.
Exactly `[0,F)` has permanent stream colours. Exactly `[F,n)` is the current
singleton tail, whose events are totally ordered above *all* earlier events.
After any nonuniversal insertion, the whole old tail and the new event are
finalized, so `F=n+1`. A universal insertion changes no finalized colours and
extends the tail. The last finalized event belongs to the last non-singleton
component; if `F>0`, the latest finalized event in each colour is one of its
two incomparable maxima. If there has never been such a component, `F=0`.

An immutable certificate has one of two interpretations:

- `Prefix(k)` denotes the exact chronological prefix `[0,k)`;
- `FrozenCuts(c0,c1)` denotes finalized events of colour `i` whose IDs are at
  most `ci`, with an explicit empty-cut representation.

**Classification.** Every ideal that contains a live-tail event is a
chronological prefix: that event is above every smaller ID, and all later
tail events form a chain. Every ideal excluding the live tail is a pair of
prefixes of the permanent colour chains, hence has a `FrozenCuts`
representation. This is a completeness statement about the actual ideals,
not a claim that every arbitrary cut pair is an ideal.

Future finalization cannot alter an old frozen certificate. Its cuts are less
than the finalized boundary at creation, and all subsequently finalized IDs
are greater. Its old colour assignments never change. A `Prefix(k)` also has
unchanging denotation, even while its events' eventual colours are deferred.

## 2. Principal ideals are not chronological prefix rows

Each old event must retain its **own principal ideal certificate**. The new
predecessor ideal is the union of those principal ideals for its supplied
parent handles. A cumulative row describing all IDs before a parent is not
a substitute.

Minimal negative control: let `a=0` and `b=1` be incomparable. The principal
ideal of parent `b` is `{b}`, while chronological prefix row `2` represents
`{a,b}`. Substituting that row silently adds a false dependency on `a`.

Cumulative rows may be used only when the retained principal certificate
actually has the `Prefix(k)` form. Rebase such a prefix to permanent cuts
only after `k<=F`, by finding the latest event of each permanent colour in
`[0,k)`. An empty prefix rebases to two empty cuts.

## 3. Exact parent aggregation and width checking

Validate every parent handle. If any selected parent lies in `[F,n)`, the
largest selected parent is universal above every smaller ID and dominates
all other selected parents. The new predecessor ideal is exactly its
`Prefix(parent+1)`. Otherwise all parents are finalized. Rebase only their
historical `Prefix` certificates, leave existing frozen cuts unchanged, and
take componentwise maxima. Union of chain prefixes is componentwise maximum;
union of these genuine ideals remains an ideal.

For a predecessor ideal excluding the live tail, test its membership of the
two latest finalized colour maxima. If it excludes both, those incomparable
maxima and the new event form an antichain of size three. If it includes one,
all events of that colour are included; the missing finalized part lies in
the other chain, followed by the live tail. If it includes both, the missing
part is only a tail suffix. These are exhaustive, so the test is complete.

This proof needs no costly discovery of arbitrary pairwise old relations:
all dependency information is obtained from actual retained principal ideals.
It still does not discover undeclared application conflicts or late edges.

## 4. Finalization and the birth certificate

If every old event is a predecessor, append a universal event and save
`Prefix(n+1)`, leaving `F` unchanged.

Otherwise, if one finalized side is missing, assign the entire live tail to
that side and the new event to the opposite side. If all finalized events
are predecessors but a suffix of the tail is missing, assign the **whole**
old tail to zero and the new event to one. A completed tail prefix is still
colour zero; there is no need to split its permanent colouring by dependency
membership.

After creating the permanent records, rebase the predecessor certificate if
needed, then advance the new event's colour cut to `n`. This is exactly the
old predecessor ideal union the new event: all old events of the new event's
colour were already predecessors, and old events in the opposite colour keep
the old cut. In the partial-tail case, rebasing before finalization would read
unavailable colour information and is forbidden.

Every event is finalized at most once. The whole history's dense row writes
are therefore linear. Queries of frozen certificates should reject an ID
beyond both cuts before attempting an unavailable live-tail colour lookup.

## 5. Two separately charged permanent-colour backends

### Dense cumulative rows

For each finalized event, save its colour and the latest ID of each colour
in the chronological prefix ending at that event. The immutable row for
prefix length `k>0` is the row at `k-1`; avoid mixing these two index
conventions. Membership and rebasing cost `O(1)`. Parent aggregation costs
`O(d)` for `d` declared handles. Finalizing a tail of length `t` and the new
event costs `O(t+1)` writes. Thus an insertion costs `O(d+t+1)` and the whole
history costs `O(n+sum d)`, because each event is finalized at most once.

### Immutable uniform runs

Every nonuniversal insertion finalizes one uniform old-tail interval and one
new event of the opposite colour. Omit an empty interval. At most two
nonempty immutable run records are appended per insertion; each event is
covered by exactly one record, so at most `n` records exist after `n` events.

A run stores `(lo,hi,colour,previous_other)`, where `previous_other` is the
latest event of the opposite colour before this run. Within the run it never
changes. For a finalized endpoint `e` in this run, the chronological prefix
ending at `e` has latest own-colour ID `e` and latest other-colour ID
`previous_other`. Binary search of the increasing, disjoint run intervals
therefore supports both exact colour lookup and exact prefix rebasing in
`O(log(R+1))`, where `R` is the run count.

Parent aggregation and membership now cost their actual run searches:
`O((d+1) log(R+1))` per insertion and `O(log(R+1))` per frozen membership query.
Structural append count is constant per insertion, and no tail-length scan
is needed. These statements count logical records; allocator growth and
physical durability are separate costs. Existing records are not extended
or merged in place when doing so would mutate historical interpretation.

## 6. Other ideal operations and limits

Once both certificates exclude the live tail, union/intersection use maximum/
minimum of the stable colour cuts after any required prefix rebasing. A
prefix that includes the live tail contains every entirely finalized ideal;
handle that dominance directly. Two prefix certificates use maximum/minimum
of their chronological endpoints. This makes cross-generation combination
well-defined without comparing coordinates from mutable colourings.

No contradiction with the explicit-recourse lower bound occurs: tail events
may change conceptual current stream in bulk when they become permanent, but
their earlier certificates used chronological prefixes and did not freeze
those provisional colours. Arbitrary historical principal-ideal queries are
still exact; this is not disposal of inconvenient historical information.

The construction is not a full serialization/dependency-discovery algorithm,
an arbitrary-width theorem, a late-edge protocol, or proof of native-value
lifetime or physical persistence. Durable publication must persist each
required principal certificate and any permanent interpretation records
before making that certificate externally observable. A claimed small cut
does not authorize forgetting the colour records needed to interpret it.

## 7. Independent review of the implemented Rust construction

Reviewed `../frozen_cuts.rs` at SHA-256
`4dc81df9151f1ed8f69146db9b842b3600e97b1543341188640790fc54df276d`.
No source edits were made by this reviewer. This section is a static proof
review, not a replacement for the separately recorded exact-Rust and Python
oracle executions.

**Index convention:** the Rust variant `Prefix(k)` uses an **inclusive event
endpoint**, denoting `[0,k+1)`. Sections 1–6 above use a prefix **length**.
Consequently Rust's `k < index.end` normalization guard and `Prefix(n)` for
the new universal event are correct. Empty ideals use two `None` cuts, not
an empty prefix endpoint.

The following implementation obligations were checked:

- Dense `append` may repeat the same `Row { color, other }` over a whole run:
  the opposite-colour predecessor is constant there; `prefix_cuts(event)`
  supplies the exact own-colour endpoint separately.
- The run intervals are appended with no gaps and never mutated; binary
  search returns the unique row covering any finalized event. Adjacent runs
  of the same colour need not be merged for correctness or the stated bound.
- `contains(Frozen)` first rejects IDs above both cuts. Thus a live-tail or
  future ID cannot reach `row()` while still unfinalized.
- `combine` normalizes only historical prefixes whose endpoint is finalized.
  An unnormalized live prefix dominates every frozen ideal; `None` sorts
  below every event endpoint, exactly matching an empty chain prefix.
- The parent loop uses `events[parent]`, the retained principal ideal, not a
  chronological prefix row. It may read a dominated old prefix even after
  discovering a live-tail parent, but these reads are counted; the stated
  `O(d)` dense / `O(d log(R+1))` run bound still holds.
- The two latest finalized maxima give complete width validation as proved
  above. Unknown handles and width-three extensions return before `append`.
- In the partial-tail branch, the old tail is finalized before normalizing
  its predecessor prefix, then the new event's opposite-colour cut advances.
  In the active-join branch, `usize::from(below[0])` selects exactly the missing
  side, and the new event takes the already included side.
- Historical snapshots record their own finalized boundary. A vertex that
  was in a snapshot's live tail is interpreted as provisional colour zero
  even if its later permanent colour is one. Vertices below that old boundary
  use immutable rows. This restores historical assignments without keeping
  an entire per-generation colour map.
- The run backend appends at most two records per accepted arrival; dense
  filled-event counts include the new event as well as any old tail. Neither
  logical count includes Vec allocator relocation.

## 8. Explicit boundary counterexamples

**Late old edge, even without increasing width.** Start with incomparable
`a=0,b=1`; the old certificate of `a` is `Prefix(0)` in Rust's convention.
Add the old-to-old edge `b<a`. The new poset has width one, but that unchanged
certificate contains `a` without its new prerequisite `b`. The up-growing
no-late-edge contract is therefore essential independently of the width bound.
Changing old dependencies requires a separately versioned/repairable meaning.

**Width three breaks the sealed-prefix argument.** Take two incomparable
pairs `C={a,b}` and `D={c,d}`, with every element of `C` below every element
of `D`. Append a maximal `x` incomparable with all four. The resulting poset
has width three. Its new vertex merges both old nontrivial incomparability
components, including the supposedly sealed one. With arbitrarily many such
serial pairs, one width-three arrival can touch arbitrarily many old blocks.
The two-tag, two-colour theorem does not generalize by merely increasing an
array length; the active-structure invariant needs a new argument.

**Reused identity is not a valid deletion implementation.** A retained prefix
certificate containing handle `0` denotes the original event with that stable
handle. Deleting its record and reusing `0` for a new unrelated event makes the
certificate answer about the wrong identity. Payload expiration or deletion
may be represented by a new milestone while preserving the causal history;
removing/reusing history handles needs a separate retirement/generation rule.
Deletion of payload data alone does not contradict this event representation.

**Space is interface-dependent.** The internal principal-event certificates
and dense/run interpretation records occupy `O(n)` space. If callers retain
`q` additional independently requested ideal certificates, their own storage
adds `O(q)` constant-sized values. No unbounded external certificate history
is included for free in the internal `O(n)` statement.
