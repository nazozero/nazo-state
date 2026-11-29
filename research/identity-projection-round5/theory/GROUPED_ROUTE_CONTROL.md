# A strong control: physical class blocks and forty count bits

Issue #34, fifth round. This is an essential countercontrol to the
three-bit permutation construction. Grouping records by a finite class is
an established technique. The scoped result below is a complete native
layout/controller, its exact minimum-movement claim within that family,
and its cost relationship to the implicit pointer family. It is not a
claim to invent grouping or a generally superior dictionary.

## 1. Representation and exact capacity

Use the same 24 owner slots and 24 explicit u16 query tags. Every owner
carries a future routing class `g in 0..7`. Keep the occupied prefix in
class order: class 0's block, then class 1's block, and so on. Order within
one class is arbitrary. Store its eight counts `c_0,...,c_7` as five-bit
fields in one u64. Each count is at most 24, so **40 explicit bits** suffice.
The total population is their sum; no additional population word is needed.

Let `s_i=sum_(j<i)c_j`, with `s_0=0`. Class i occupies exactly
`[s_i,s_i+c_i)`. Counts and owner positions uniquely determine every
resident's future class. Every future-class assignment has such an
arrangement whenever its total population is at most 24. There is no
fixed class quota and no Hall loss from a skewed class distribution.
Tags move with owners, native allocations stay fixed, and duplicate tags
or full hashes do not collapse identities.

In a complete four-line tile, 48 tag bytes plus an 8-byte overflow owner
plus the 8-byte packed count word fit **exactly in 64 bytes**. The other
three lines contain the 24 owners. Thus three future bits per live owner
do **not** force a fifth line: the naive 72-bit per-slot field is not an
information lower bound once physical grouping is allowed.

The number of count vectors at full population is
`C(31,7)=2,629,575`, requiring 22 bits if an optimal fixed-count code is
used. Allowing every population from zero through 24 gives
`C(32,8)=10,518,300`, requiring 24 bits if population is not supplied
separately. The simple 40-bit implementation avoids introducing another
enumerative decoder. Those counting bounds do not imply cheaper CPU work.

**Prior-art and stronger space control.** The Prefix Filter authors describe
quotient-ordered lists, grouped remainder storage, and unary list counts in
[§5.1 of their paper](https://www.cs.tau.ac.il/~mad/publications/vldb2022-pf.pdf).
Its §5.2.2 also tests SIMD matches before paying for a list-boundary decode
when a negative result permits that shortcut. For eight lists and at most
24 residents, that unary header uses at most `8+24=32` bits. Consequently,
the forty-bit counters here are neither a new grouping architecture nor a
space optimum: their fixed fields buy simple arithmetic. A native-owner
version of the unary header is another valid same-line control, although
it is not implemented or timed here. The complete Prefix Filter is
incremental; its whole-filter measurements cannot replace deletion-capable
exact-map controls. The
[VQF authors' implementation](https://github.com/saltsystemslab/vqf)
supports insertion, membership and removal with SIMD. These predecessors
bound the originality claim; the scoped work here is the exact native
ownership contract, proved local controller and charged growth relation.

### 1.1 The same count word is a query certificate

Let `B=32`, `C=sum_i c_i B^i`, and `R=sum_(j=0)^7 B^j`. In the ordinary
integer product `C R`, coefficient j for `0<=j<=7` is the prefix sum
`p_j=sum_(i=0)^j c_i`. Every coefficient of the entire product is at most
the total population 24, strictly below the base 32. Hence there are no
inter-digit carries. The low forty bits of `C.wrapping_mul(R)` are exactly
the eight packed prefix sums; discarding high u64 product bits cannot
alter those low coefficients.

For a query's known future class g:

`start = 0` if `g=0`, otherwise digit `g-1` of the product;

`end = digit g of the product`.

Thus one fixed-word multiplication and field extractions give the exact
candidate interval `[start,end)`. For the two-bit-per-u16-lane SSE movemask
used by the prototype, its interval mask is

`((1_u64 << (2*end)) - 1) XOR ((1_u64 << (2*start)) - 1)`.

All endpoints are at most 24, so the largest shift is 48. Intersect that
mask with the ordinary full-tag match mask. If the interval is empty, no
main owner can have this class; otherwise only owners in the interval can
match. This is exact class exclusion, not a probabilistic filter. Full
fingerprint and key collisions still receive exact native equality checks.
An overflow chain remains a separate obligation: main class count zero
does not establish global key absence.

The scalar count word therefore supplies **candidate support, main negative
class exclusion, legal movement boundaries, and future split classes**.
It is a maintained field in the already read compact line, not a separate
per-key Locator or uncharged finder. Prefix multiplication is a standard
packed-arithmetic technique; its valid carry bound here is part of the
representation proof.

Under independent uniform three-bit classes and fifteen-bit fingerprints,
conditioned on the current tile, the expected false main candidates for
class g are `c_g/2^15`. Averaged over eight equally likely query classes,
the expectation is `n/2^18`. This improvement over a free 15-bit filter
uses real information carried by the count word **and physical grouping**;
it does not contradict the fixed-tag budget theorem. With d of the three
class bits already consumed by routing, the effective joint discrimination
is `18-d` bits under the same conditional random model. Adversarial hashes,
admission correlations and full-hash collisions are outside that expectation.

The independent oracle checks 100,008 count vectors and all eight derived
intervals per vector, including every 24-record single-class extreme. Its
reference computes ordinary prefix sums and explicit lane-mask unions,
separately from the packed multiplication.

## 2. Closed insertion with at most seven survivor moves

Suppose the total population n is below 24 and a new owner has class a.
Start with the vacancy at slot n. Visit the nonempty classes after a in
descending class order. For each such class i, transfer its **first**
owner at old position `s_i` into the current vacancy. The vacancy is then
at `s_i`. Finally insert the new owner in the vacancy at old position
`s_a+c_a`, and increment c_a.

For a later class `[s_i,e_i)`, its new interval is `[s_i+1,e_i+1)`.
Moving the old first owner from `s_i` to `e_i` leaves every other owner
where it is and realizes that interval. Empty classes need no work. This
gives at most `7-a<=7` surviving transfers, all directly into vacancies,
plus the incoming owner's placement. Only c_a changes in the packed count
word; the prefix boundaries are derived, not maintained in separate fields.

**Optimality inside the grouped family.** Every nonempty later class's
old first owner lies outside its mandatory new interval, so at least that
owner must move. The controller moves exactly one per such class and none
else. It therefore minimizes the number of changed surviving identities
within this family. This is not an optimum across all possible families,
nor a minimum CPU-time theorem.

## 3. Closed deletion with at most eight survivor moves

Remove the requested exact owner from its slot in class a. If it was not
the last owner of that class, move the class's old last owner into the
hole. Now the hole is at old `s_a+c_a-1`. Visit each nonempty later class
in ascending order. Move that class's **last** owner into the current hole;
the hole becomes its old last position. Decrement c_a after the moves.

A later old interval `[s_i,e_i)` becomes `[s_i-1,e_i-1)`; transferring
the old last owner from `e_i-1` to `s_i-1` achieves this while preserving
every other owner position. Thus deletion performs at most one move inside
class a and one for each of at most seven later classes: **eight**.
Every transfer enters a vacancy and each moved survivor moves once. No
exchange cycle or temporary native owner is needed.

**Optimality inside the grouped family.** If the requested owner is not
its class tail, the old tail lies outside its class's shortened interval
and must move. The tail of every nonempty later class likewise lies
outside that class's new interval. These are distinct forced identities,
and the controller moves exactly them. It is therefore endpoint-movement
optimal in the stated family.

Both bounds extend immediately to q fixed classes: insertion at most q−1
and deletion at most q surviving transfers. They depend on the number of
classes, not the total record capacity. This distinction matters when
contrasting the bounded local construction with #26's globally dense
ordered-product lower bound.

## 4. Why the comparison is not a pointwise dominance theorem

The grouped family uses one count word and less decoding than the current
pure-permutation constructor, but it need not move fewer identities on
every request. A concrete counterexample uses 24 slots:

- The canonical pure-permutation family with one address 20 of class 3
  has rank 3 and places it in slot 3.
- Insert address 10 of class 1. In sorted-address order the three-bit
  message is `1 + 8*3 = 25`. Unranking the two-position injection gives
  slots `(1,3)`: the old owner stays at slot 3, so zero survivors move.
- In the grouped family, the old class-3 owner starts in slot 0. Inserting
  class 1 requires it in slot 1, so one survivor moves.

Thus neither the measured averages nor the upper bounds justify a
universal monotone movement dominance claim. Conversely, pure permutation
can change 23 survivors and execute additional temporary-cycle transfers
on one request, whereas the grouped controller never exceeds the proved
seven/eight direct transfers. Both touch only the same three owner lines
and compact header at the persistent layout level; actual touched subsets,
instructions, data dependencies, temporary stack accesses and coherence
still differ.

## 5. A useful exact transformation under growth

Interpret class g as the next three low routing bits after the current
tile address. A first split chooses child `g & 1`. The remaining future
class is `g >> 1`. Because the old blocks appear in increasing g order,
the even classes form an increasing class order in one child, and the odd
classes in the other. Their remaining counts are simply the even or odd
subsequence of the old eight counts. The same rule repeats for the next
two splits.

For initial directory width `b0` and a `w`-bit hash, require `b0+18<=w`; if
the explicit fifteen-bit tag begins after these three future bits,
those first three splits consume only the grouped routing information and
preserve all fifteen tag bits as conditional query discrimination. Main
owners can be routed without dereferencing their native hashes. They can
be streamed in class order into empty child tiles; counts and tags are
updated alongside ownership. As elsewhere, old overflow records need
their own route information and are explicitly charged.

This is a proved family transformation, not an implemented global resize
benchmark in the standalone local fixture. It should be a strong control
for any future three-bit permutation-map integration. Replenishing further
unknown bits still requires a real information source.

## 6. Matched local experiment contract

`permutation_window.rs` implements both families with the same 24 owning
Box slots, 24 tags and 256-byte aligned size on this 64-bit target. The
three-bit permutation code has no persistent count/label word; the grouped
control has the 40-bit counts and a reserved overflow head. Native objects
are the same type in each run. The bounded fixture does not implement
global routing, overflow lookup, concurrent publication or persistence.

The default mode checks every injective placement for up to eight slots
against independent lexicographic enumeration, verifies the capacity
theorem, then exercises both native controllers with repeated removal,
reinsertion, identical tags, address stability and exact destruction.
The source-bound receipt records the executed version.

An optional release-build `--bench 128,4096 6` mode emits balanced-order
six-round CSV for two footprint sizes. It measures:

1. Building full 24-owner tiles, including fresh native allocations and all
   local representation maintenance. Final destruction is outside this
   timer and is stated explicitly.
2. Repeated complete routing passes that read every owner word and decode
   its future class, without native-field loads. Time is divided by routed
   records; this is batch cost, not a service-latency distribution.
3. Repeated exact local delete/reinsert requests under the same supplied
   key/class trace, query tag matching, native equality, destruction,
   allocation and layout maintenance. Both controls update the same
   expected-state trace; classes are independently supplied as stated below.

In this bounded fixture, **future class is an independently supplied
per-insertion attribute**. The timed churn reinserts the same serial key
with a changed class. It therefore measures local deletion/reinsertion with
retagging, and is **not** an unchanged-key deterministic-hash dictionary
churn trace. This semantic scope is identical for both controllers. The
class-restricted negative-query helper is verified independently; the
timing harness uses the common ordinary tag lookup and does not claim to
measure a complete map using the class interval filter.

Complete key/payload/future results are verified outside timed regions.
Address-dependent routing digests may differ across allocation runs;
semantic build and churn checksums must agree for matching conditions.
The local experiment cannot establish a general dictionary or engine win.
It can reveal whether eliminating the explicit count word compensates for
the current rank/unrank and rearrangement work.

## 7. What relationship survives the countercontrol

The common resource is the number of distinguishable **joint physical
states**, not the number of explicit per-owner bits. A 40-bit class-count
word plus grouped placement and a zero-bit word plus general owner
permutation both encode 72 future bits at full capacity. They distribute
information differently and consequently have different update and decode
costs.

The #28 count-space viewpoint supplies a locally maintainable geometry;
#26 supplies a closed, implicit exact-identity family; #34's physical-cost
requirement forces the count word, moves, decode dependencies and cache
line occupancy into the same comparison. The next mathematical target is
therefore a family with a better **joint information, local repair and
decode** tradeoff, not simply making an already co-located count word
implicit. No general breakthrough follows from either construction alone.
