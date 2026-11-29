# Fixed writer planes with overlapping tree paths

This is a parameterized mathematical construction. It does not implement
general writer admission, changing ownership or multiwriter transactions in
Rust. It deliberately pays for separate edge words and a fixed owner map.

## 1. State and admitted operations

Let T be a fixed tree with hidden root h and visible positions Q. Partition Q
into fixed domains `D_0,...,D_(K-1)`, with owner function `omega(v)`. Each writer
k has its own edge-word plane `c^k`. A physical tree edge therefore has K
distinct atomic slots; writes to `(edge,k)` and `(edge,j)` cannot overwrite
one another when k differs from j. No shared generation is used.

The global mathematical labels are

```
x = a + B (XOR over k of c^k).
```

Here addition is XOR, B is the fixed incidence matrix, and a is a fixed affine
offset. The usual layout puts the entire offset at the hidden root.

Each plane has exactly one serial writer, fresh generations and no abort or
tag reuse. Writer k may replace only a visible position in D_k. A prepared
replacement changes that position by delta and compensates its own plane's
hidden root by the same delta. It uses the root-to-target path with the
target-adjacent anchor installed last, as in `OBSERVABLE_BOUNDARY.md`, and no
settlement stores. Different planes may be pending simultaneously and their
paths may coincide on every physical tree edge they traverse.

The initial decomposition may be arbitrary provided it encodes the required
initial vector and each plane has a defined zero-sum contribution. For any
visible v, every plane except `omega(v)` then has a **constant** logical
contribution at v. It need not be zero under an arbitrary initialization.

## 2. Correctness of collecting every plane

For one visible point query, collect all incident words in all K planes,
reduce generations separately in each plane, obtain any needed phase/anchor
observations, then validate every collected word. All extra observations are
between the two collections. Generations from different planes must never be
compared as if they were one global sequence.

Fresh, nonrepeating words give a common stable interval I: after the last
first-collection load and before the first validation load. Every collected
word has the same content throughout I. The single-plane theorem gives, for
each plane k, a time `t_k in I` at which its returned point contribution is
correct. Its generation and anchor rules are local to that plane; unrelated
writers do not change them.

**Point-read theorem.** Choose `t=t_omega(v)`. Every other plane's contribution
at v is constant, so its value at its own sample time equals its value at t.
The XOR of the returned contributions, plus the fixed offset, is therefore
the exact global visible value at t. The read is linearizable.

This is the one-varying-contribution argument. It does not assert that the
vector of phase observations is an atomic snapshot. A non-owner plane's
contribution stays constant even at its commit event: that event changes only
its own target and the hidden root, neither of which is v.

For a degree-three tree the straightforward successful attempt uses at most
`6K` incident-word loads and up to K additional anchor loads. Dense storage is
`K|E|` packed words, plus K private writer states and the ownership/addressing
representation. It is not the original three-probe tree representation.

## 3. Initialization permits selecting only the owner plane

A stronger initialization removes the need to inspect unrelated planes.
For each visible v put `x_v+a_v` in plane `omega(v)` and zero in every other
plane. Set each plane's hidden coordinate to the XOR of that plane's visible
contributions. Each plane then has total XOR zero and has a unique tree-edge
encoding. The global affine offset supplies the required total XOR.

By induction, a non-owner plane's logical contribution to v is always zero:
its admitted replacements never target v. Consequently

```
visible_read(v) = a_v XOR read_plane(omega(v), v).
```

The single-plane linearization point is also a global point-read linearization
point, regardless of what other writers are doing. Other-plane writes cannot
invalidate this query's word collection because its atomic slots are distinct.

The owner must be known correctly. A lookup in an immutable owner table and
the mapping `(edge,owner)->slot` are charged work; they are not free key-to-row
discovery. If initialization instead puts all values in plane 0, blindly
returning only another owner's plane is wrong. One must reinitialize as above
or maintain the explicitly charged constant foreign contribution per point.

With the address-carrying anchor decoder, a successful selected-plane query
uses at most six incident loads plus one possible additional anchor load;
the extra load is zero when that plane is quiescent. With the separately
proved replacement-only `LOCAL_SEAL.md` decoder, it uses only the six incident
collection/validation loads in every successful attempt. These counts still
exclude owner and slot discovery and do not establish a hardware latency.

## 4. Operand preparation is part of correctness

Before publishing a replacement, writer k obtains its target's current value
using the correctly validated point reader above, then computes
`delta=current XOR requested`. Its own prior operation has completed, and no
other writer is allowed to change that visible position. Hence the observed
operand remains the correct logical old value until this writer begins the
new operation. Pending repairs in other planes cannot invalidate it.

This proof does not read unvalidated projected edge words from another
writer's pending plane. It does not execute FnOnce or acquire arbitrary
multi-key snapshots. Inputs and side effects for those operations require a
separate admission/staging argument. A writer must reject targets outside its
fixed domain; disjoint planes alone do not make shared-target replacement
operands current.

For the ownership-aligned initialization, a narrower operand shortcut is safe:
the writer can read the completed projection of its own plane directly, adding
the fixed visible affine offset when present. Its
exclusive capability starts no new operation until its preceding repair is
complete, and other writers cannot alter that plane. Foreign logical
contributions at this target are zero. This removes unnecessary writer-side
validation in this special case; it does not justify projecting a mixture of
other writers' unfinished components in the earlier fixed-edge-color model.

## 5. A restricted visible-vector query

For this **single-visible-target replacement** interface, collect the union
of all queried positions' owner-plane incident words, make needed point
observations, and validate that entire collection. Charge the union's
construction, or simply retain duplicate loads instead of claiming free
deduplication.

Every commit that changes a queried visible value writes its target-adjacent
anchor, which belongs to that collected footprint. Nonrepetition therefore
prevents such a commit inside the common stable interval I. All queried
visible values are constant throughout I. Each point decoder returns its
correct value at some time in I, so they all describe the same vector at any
chosen time in I.

The vector statement does not cover visible-visible swaps or general batches
whose one committing anchor may lie outside the footprint of another changed
visible point. With `LOCAL_SEAL.md`, no outside phase observations remain and
the accepted union directly supplies a coherent pure local decoding. This
is a mathematical snapshot construction, not an implemented transactional API.

## 6. Why the hidden root cannot be queried by this protocol

The fixed arithmetic tree first permits the following example at n=6. Start
with all-zero plane values. Writer A replaces visible vertex 4 by 1; writer B
replaces visible vertex 5 by 2. Their logical domains are disjoint. Both paths
start with edge 0=(0,1), but in different planes. A's anchor is edge 3=(1,4),
and B's anchor is edge 4=(1,5).

1. Install both planes' non-anchor edge 0, with deltas 1 and 2 respectively.
2. A root query collects every root-incident word. Both anchors are outside
   that collection.
3. Read A's old anchor, so A's phase is pending.
4. A installs its anchor and commits; B then installs its anchor and commits.
5. Read B's new anchor, so B's phase is committed.
6. Validate every collected root-incident word; none changed.

The reader returns hidden contribution 2. The actual hidden sum was
`0 -> 1 -> 3`; it was never 2. Both phase observations were individually
correct, all words validated, and no generation wrapped. Thus excluding the
hidden root is a **correctness condition**, not merely a favorable read-cost
assumption. The separate local-seal decoder has an even simpler hidden-root
negative control recorded in its own proof.

## 7. Costs and unproved extensions

Dense planes cost K times the edge-word storage. Under the current 64-bit
packed-word model that is `8K|E|` data bytes, before array headers, ownership
tables, allocation and writer state. Each replacement writes its path only
in the owning plane; its count remains L stores and no settlement or separate
publication store. No statement about hardware RMW instructions follows from
not calling an explicit Rust RMW primitive.

The sparse mathematical construction retains a plane slot only on edges whose
child subtree contains a position owned by that plane. The exact count is
`sum_e colors(subtree(e))`; the independent derivation in
`../sources/PLANE_REVIEW.md` proves an `O(N(1+log K))` bound for this balanced
tree. No sparse addressing implementation is supplied. Sorted owner lists per
edge are a possible charged lookup, with extra metadata and logarithmic search;
they do not preserve the dense layout's constant-time arithmetic slot calculation.
`checker/planes_algebra.py` is a small coherent-state control of the fixed
two-plane algebra and permanent-zero omission rule, not a concurrent reader
history test or a Rust multiwriter implementation.

Fixed partitioning is an essential restriction. This construction does not
solve dynamic reassignment, shared logical ownership, cross-owner writes in
one atomic transaction, arbitrary-key lookup, reclamation, TTL or durability.
It provides independent writers despite overlapping **tree paths** by paying
for distinct physical words; it does not make overlapping atomic slots safe.
