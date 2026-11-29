# Fixed writer planes: representation and cost review

Issue #25, theoretical follow-up after frozen checkpoint
`4b73c51bee0afc3814e1ccd09a294ef6521e39a4`.
This document reviews a proposed construction. It does not certify new code,
claim executed experiments, or change the frozen implementation.

## 1. The correct algebraic description

Let there be `N` visible vertices, hidden root 0, `N` tree edges and `K`
nonempty fixed writer domains. Give writer `k` its own edge-coordinate plane
`c_k`; let `F` denote the fixed-width binary scalar space. The visible state is
obtained from

```
c = (c_1,...,c_K) in direct_sum_k F^E
x = a + B sum_k c_k = a + [B B ... B] c.
```

Here the inherited affine offset is confined to the hidden root (and is zero
in the balanced prototypes). Any additional visible affine offset must be
included explicitly in initialization and decoding.

This is a direct sum of physical coordinate spaces followed by a linear
aggregation map. The planes are simultaneous independently owned contributions,
not a sequence of historical versions selected by a timestamp. Calling the
whole construction MVCC would obscure this distinction. It nevertheless uses
a familiar principle: separate independently writable components and combine
their meanings. It is not evidence that direct sums, superposition or fixed
partitioning are new techniques.

The full physical coordinate space has substantial representational redundancy.
For a tree, the aggregation kernel contains `(K-1)|E|` free scalar coordinates,
or `w(K-1)|E|` binary dimensions for `w`-bit scalars. Ownership constraints
restrict which of those states are reachable.
The representation exchanges storage and addressing work for independence of
writer stores; it does not solve arbitrary conflicting read/modify/write
transactions.

## 2. Owner selection eliminates the need to read all planes

Let `D_k` partition the visible positions. Initialize each plane's **logical**
visible vector to the application's value on `D_k` and zero elsewhere, and
balance that plane at root 0. Each writer then replaces only positions in its
own domain, using the proved hidden-root path construction. Inductively,

```
visible contribution of plane k at v = 0 whenever v notin D_k.
```

The statement holds under the phase interpretation during installation as well
as after completion. Therefore a query at `v` can find `owner(v)` and read only
that plane. The single-writer reader proof applies directly; unrelated writers
cannot overwrite its observed words. The writer's old operand also comes from
its own plane. There is no need for `3K` first-collection words or a vector of
independent phase samples for this point interface.

This shortcut requires the initialization invariant. If all initial values are
placed in plane 0, another owner's plane alone generally returns zero instead
of the initial value. Such a layout needs a known, charged constant foreign
offset at each position and adjusted replacement arithmetic. Initializing
values in their owner's plane avoids that extra interface. Applying the
single-writer `replace(v,next)` blindly to an arbitrary decomposition is wrong.

The more general all-plane reader can still be studied separately. For fixed
disjoint visible target domains, the earlier one-logical-owner argument gives
a route to point-read linearizability. That reader is not needed to obtain the
owner-selected construction above.

## 3. Dense and sparse storage

Dense planes allocate `K N` packed atomic edge words. A known `(edge,owner)`
pair can use arithmetic indexing, but the owner must first be known and the
total allocation is charged. A writer label need not consume bits in every
atomic word if the immutable layout determines it.

A sparse representation is sound with the following **fixed-domain** rule.
For the edge leading into subtree `T_u`, allocate a slot for color `k` exactly
when `D_k` intersects `T_u`. Otherwise that plane's edge value starts zero and
no permitted target-to-root path can ever update it. It is a permanent zero,
not a temporarily missing version. Its slot can safely be absent.

Thus the atomic slot count is

```
S = sum_(u != root) number_of_colors(T_u)
  <= sum_(u != root) min(K, |T_u|).
```

For the present balanced arithmetic tree, this is `O(N(1+log K))`, with `K`
clamped to the number of nonempty domains if necessary. At depth `d` there
are `O(2^d)` vertices; their subtrees are disjoint and contain at most `N`
visible vertices in total. That level contributes at most
`min(O(K 2^d), N)` slots. Summing the upper levels through depth about
`log2(N/K)` gives `O(N)`. The remaining `O(1+log K)` levels each contribute at
most `N`. This uses the balanced-tree height bound; it is not valid as an
`O(N log K)` bound for arbitrary long chains. For a chain with distinct owners,
the same exact slot formula can be quadratic.

The slot bound does not establish cheap addressing. For example, sorted owner
vectors per edge require immutable color keys, offsets/lengths and exact search.
A point query performs up to three such lookups, including searches that prove
a slot permanently absent. Binary search costs `O(log min(K,N))` metadata
accesses per edge. A writer performs a lookup at each of `L` path edges, giving
up to `O(L log min(K,N))` lookup work in that straightforward implementation.
Static addresses can be retained for the validation pass; no second search is
intrinsically required. Hash tables or precomputed maps change the tradeoff but
do not make their storage, initialization or accesses free.

Required accounting includes all of:

- `8S` atomic payload bytes for a 64-bit layout, or `8KN` for dense planes.
- Owner keys per sparse slot, edge offsets or container headers, the
  `owner(v)` locator, allocations and alignment. A `(color,AtomicU64)` struct
  can occupy more than the sum of its nominal field widths.
- Per-writer generation and unfinished-operation state; initialization of the
  owned logical vectors and their encodings; route work and operand reads.
- Actual metadata loads, incident atomic loads, validation and retries. The
  owner-selected reader still performs up to six incident atomic loads per
  successful attempt. The original anchor variant may add an anchor lookup/load.
- Setup/teardown reference counting and cache-line contention between distinct
  slots. Disjoint atomic words do not establish uncontended cache behavior.

The original anchor packing remains `16+16+16+16` bits. The separately proposed
local-seal rule can replace its address with one bit and enlarge the generation
field, but it does not remove sparse incident-slot lookup. See
[SEAL_REVIEW.md](SEAL_REVIEW.md) for that rule's narrower operation contract.

## 4. Correctness and progress boundaries

Each plane requires one serial, nonduplicated writer capability, fresh local
generations, no wrap and the original complete-or-block unfinished-operation
discipline. Counters belonging to different planes are not comparable; maxima
must be formed within a plane. Dynamic reassignment of an owner, writer
replacement with reset counters, or changing an omitted slot into a live slot
requires a new coherent transition and reader-pause proof.

With owner selection, readers need only the ordinary one-plane progress claim:
they can retry under that writer's continuing incident changes, and complete
once the relevant words stop changing. Writer path work is bounded before
finite exhaustion; a forgotten unfinished repair can block its writer. No
wait-free read bound or universal writer-failure recovery is obtained.

The hidden root must remain outside the all-plane public query interface.
There is a concrete counterexample even with disjoint visible domains: in the
six-vertex tree, A replaces vertex 4 by delta 1 and B replaces vertex 5 by
delta 2. Stage each plane's root edge 0. A root reader samples A's anchor 3
before commit, then A and B commit, then it samples B's anchor 4. All root
incident words remain unchanged, yet it returns 2 while the true root passed
only through `0 -> 1 -> 3`. An owner-selected root query has no valid unique
owner either. Excluding this coordinate is a correctness premise here.

For the interface containing only single visible replacements whose committing
anchor is incident to their sole changed visible position, a stronger joint-read
lemma is available. Collect and validate the union of queried positions'
owner-plane incident words. Throughout the common frozen interval, no queried
visible value can change: such a change would require a store to its observed
committing edge. Component decoders evaluated inside that interval therefore
form a joint visible snapshot. This argument does not transfer to general swaps
or batches whose changed queried positions need not observe the committing edge;
the earlier two-writer vector counterexample remains applicable there.

These are fixed-partition constructions. Overlapping physical routes become
safe by using different slots; overlapping logical targets, cross-domain atomic
commits, arbitrary keys and native reclamation remain separate questions.
