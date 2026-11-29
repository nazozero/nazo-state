# Future-sufficient projections and the cost of a capacity split

Issue #34, fifth round. This is the second candidate after the joint
eligibility projection. The first candidate exposes a useful local
query/repair relation, but free placement with a fully used fingerprint
budget is an essential negative control. This note asks a different
question: can the projection already read for queries also provide the
information needed for future capacity changes, so that migration avoids
native-node reads?

Storing hash bits, quotienting by bucket location, and partial-key migration
are established ideas. The statements below are scoped derivations for the
fixed physical family and its complete cost ledger. They do not establish
worldwide novelty or a general dynamic-dictionary breakthrough.

## 1. Exact representation parameters

Use a deterministic full `w`-bit hash `h(k)` and an outer directory with
`2^b` local tiles. The tile address is the low `b` bits of `h`. Within each
tile, every main owner may occupy every slot: eligibility is the full
region set. A compact nonzero lane stores an occupied marker and a `t`-bit
tag. Native nodes retain the full key, cached full hash and non-Clone
value, and exact key equality resolves every hash or tag collision.

Freeze an initial directory width `b0` and choose the retained tag

`T(h) = (h >> b0) & (2^t - 1)`.

At growth age `d`, the current directory width is `b=b0+d`. Keep the same
tag bits. Require `0<=d<=t` and `b0+t<=w`. The `r=3,c=8` physical family
has 24 owner slots and a 64-byte compact header; here the live tag can use
all fifteen non-occupancy bits of each u16 lane. There are no stored
eligibility bits because eligibility is implied by the family.

Compare an eager projection whose current tag is

`T_eager(h,b) = (h >> b) & (2^t - 1)`.

That eager tag retains `t_e=min(t,w-b)` unconstrained fingerprint bits at
width `0<=b<=w`; it retains the full `t` only when `b+t<=w`. All comparisons
below that write the eager width as `t` require this additional condition
(equivalently `b0+d+t<=w`). Computing a full-width next tag from the old one
needs a new high bit. Reading
the node's cached full hash is the prototype's explicit source of that bit.
One can choose a different stored summary instead; its bytes, maintenance
and accessible information would then be part of the comparison.

## 2. Closure of a split under the retained tag

**Theorem 4 (native-read-free main split).** At age `d<t`, the old tile
address `i` and retained tag `T` determine the record's exact child tile
after doubling:

`s = (T >> d) & 1`,

`i_child = i | (s << (b0+d))`.

Thus every old main owner can be routed to its new tile by reading only its
compact lane and owning-pointer slot, without reading its node's full hash,
key, or payload. The tag remains valid without transformation.

**Proof.** The selected tag bit is bit `b0+d` of `h`. The parent address is
the lower `b0+d` hash bits. Appending the selected bit therefore gives
exactly the lower `b0+d+1` bits. The tag definition still uses `b0`, so no
tag content changes at the new age. Copying the same tag and owner
association maintains the invariant. QED.

This is a source-access theorem, not a zero-cost resize. The controller
still reads old compact and owner regions, allocates/initializes the new
directory, writes destination tags and owner pointers, and handles overflow.
The logical object is kept alive by exactly one owner throughout the
sequential transfer. Moving that owner does not move its native allocation.

At free-placement capacity `K=rc`, all old main records in one source tile
number at most `K`; after one split, either child receives at most `K` of
those records. Therefore **main-to-main splitting alone cannot overflow a
child**. This observation does not include old overflow records. They may
need native-node hash reads to choose children, and some may then enter the
new main slots. Their work is separately charged.

Repeated application proves closure for all `d<=t`. Deletion and reinsertion
use the same fixed tag formula, so they do not require remembering a key's
insertion age. No new per-record Locator is introduced. If shrinking is
permitted, a parent can be derived by dropping directory bits, but a merge
can overflow because it combines up to twice the main capacity; the split
no-overflow argument cannot be reversed.

## 3. The negative-query information consumed by growth

At age `d`, every key already assigned to a given tile has the same lower
`d` bits of `T`: they are bits `b0..b0+d` of the tile address. These bits no
longer discriminate residents of that tile. The remaining `t-d` tag bits
do.

**Theorem 5 (conditional candidate count).** Assume absent-query hashes and
resident hashes are independent and uniform in the relevant unused hash
bits, conditioned on reaching the same tile, and assume that its `n` main
residents were selected without using the remaining `t-d` tag bits. A
retained-window query has

`E[false main candidates | n] = n / 2^(t-d)`.

For the eager projection the corresponding expectation is
`n / 2^min(t,w-b)`, under the same conditional selection assumptions. It is
`n / 2^t` when `b+t<=w`.

**Proof.** For each resident the tile fixes the lower `d` tag bits in common
with the query. Equality of the other bits has probability `2^-(t-d)`.
Linearity of expectation sums this probability over the `n` residents;
independence between different residents is not needed for the expectation.
The available eager bits lie wholly outside the current tile bits, giving
`2^-min(t,w-b)`; unused high positions beyond the hash width are constant.
QED.

If independent resident fingerprints are also assumed, the probability of
at least one false main candidate is

`1 - (1 - 2^-(t-d))^n`.

This latter formula needs the extra independence assumption; the expected
count formula does not. Neither is a guarantee under adversarial keys,
forced full-hash collisions, biased hashes, or an admission algorithm that
selects residents using those fingerprint bits.

The cost consequence is conditional. A false tag candidate may cause an
owner-line read, native cached-hash read, and potentially full-key equality.
Several candidates can share owner or native cache lines; expected candidate
count is not a count of physical cache misses or memory transactions. The
actual getter and its CPU timing must be measured.

For `t=15` and `n=24`, the predicted false-candidate expectation changes
from `24/32768` at age zero to `24/1024` at age five and `24/32` at age ten.
These are mathematical predictions, not measured hardware results.

## 4. A sharp information boundary for the claimed interface

**Theorem 6 (joint route/filter budget).** Condition on the current tile,
fixed owner-slot layout, and all other data accessible without native reads.
Suppose an admissible input family independently realizes every one of
`2^d` future route strings and `2^f` specified filter classes. A
self-contained tag from which both the route string and filter class must
be decoded needs at least `d+f` bits.

**Proof.** Two different `(route, filter)` pairs must have different tag
codes because at least one required decoder result differs. There are
`2^(d+f)` pairs. A `t`-bit tag has at most `2^t` codes, so `t>=d+f`.
The retained-window projection attains this count when it stores exactly
those independent bits. QED.

The quantified conditions matter. This is not a lower bound on every
dictionary, every approximate filter, or every adaptive joint encoding.
Physical ordering, spare slots, owner addresses, additional header fields,
nonuniform code lengths, or another maintained index can carry extra
information. They must be included in the accessible representation and
its transition cost. The lower bound does not discard the physical
permutation information developed in #26.

An equivalent no-go statement applies at window exhaustion **when an unused
hash bit remains**, namely `b0+t<w`. Choose
`h0` and `h1=h0 XOR 2^(b0+t)`. They have the same current tile at age `t`
and the same retained tag, but the next split requires opposite children.
Keep every accessible pointer and slot arrangement fixed while changing
the hidden node hash between these states. A tag-only splitter produces
the same decision in both and is wrong in one. It must obtain new
information or stop growing. Reading the cached full hash and refreshing
the tag is a correct, charged response. If `b0+t=w`, there is no such pair
of distinct w-bit hashes: the hash routing width itself is exhausted, and
additional capacity requires another routing policy rather than a fabricated
next hash bit.

## 5. What is actually saved and what is transferred

For one split, let `M` be old main owners and `S` old overflow owners. Under
the declared implementation:

| Work | Eager refreshed tag | Retained tag, age below t |
|---|---|---|
| Old main compact-region reads | Required | Required |
| Old main owner-handle reads | Required | Required |
| Old main native cached-hash reads for routing/tagging | One per record in this implementation | Zero |
| New main tag/handle stores | Required | Required |
| Old overflow node reads | Required | Required unless another charged projection exists |
| New native payload allocations caused solely by resize | None | None |
| Native key/value byte copies caused solely by resize | None | None |
| Subsequent negative-query effective filter width | min(t,w-b) | t-d |

The saved main-node reads can be substantial when nodes are large or cold,
but a dependency-free sum of these counts is not a CPU latency prediction.
The split streams the directory and may overlap independent reads; later
queries can be serially dependent. Allocation, page initialization and
spill handling can dominate both variants. The comparison must use the same
node layout, allocation, capacities, split schedule, hash, owner access and
output verification; a faster map with weaker collision semantics is not a
valid control.

A retained projection deliberately trades future migration reads against
query discrimination. It is not an unqualified free metadata elimination.
The experiment should keep the full growth cost and both successful and
negative post-growth queries, including forced collision traces, instead
of reporting only the favorable split loop.

## 6. Executable checks and scientific status

The independent `projection_oracle.rs` checks the split equation for
19,260 cases across tag widths one through six and several starting
directory widths, and checks the exhausted-bit indistinguishability pair.
The proof itself is parameterized. The production candidate still needs
exact native ownership, cached hash and overflow tests, as well as
independent inspection that its actual split path does not dereference main
nodes.

This is a useful new experiment in the project because it identifies a
specific removable dependent access and a compensating loss of current
filter information. Whether the net complete-path tradeoff is useful is an
empirical question. Existing quotienting and dynamic fingerprint-table
literature must be checked before treating the construction as a new
algorithm rather than a rediscovery or scoped application.

### Finite-width correction found in R3 review

The R1–R3 wording omitted `b0+d+t<=w` from its full-width eager comparison
and omitted `b0+t<w` from the exhausted-window pair. For `w=4,b0=2,t=2,d=1`,
the eager expression `(h>>3)&3` has only one variable bit, so its expected
false main candidates are `n/2`, not `n/4`. The corrected formula above
covers this boundary. The retained-window routing theorem is unchanged.
All archived experiment parameters leave enough high bits for their eager
tags; this correction does not relabel source-bound measurements.
