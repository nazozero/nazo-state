# Ordered block product: logarithmic discovery with a proved linear cascade

Proof-only follow-up to `RANK_TWO_THEOREM.md`, Issue #26. The accepted
79-state family, prototype and executed receipts are unchanged. This note
is a mathematical composition of the accepted local controller; it is not
a newly executed implementation, benchmark or concurrent protocol.
Sorted block arrays, binary search and boundary cascades are familiar
techniques. Their precise composition with this implicit local family is
the baseline proved here; no priority claim is made for those techniques.

## 1. Representation and result

Fix `B>=1` four-slot blocks. Each block uses the accepted physical family,
so its exact keys and native values are decoded without a stored home bit.
Exact keys are `(q,h)`, `h in {0,1}`. Order them lexicographically by the
given total order on `q`, then by `h`. Internal physical slot order remains
whatever the local family permits; records inside a block are not required
to appear in sorted slot order.

Block indices refer to a fixed physical block order. Relabeling blocks,
rotating their directory or changing a global base pointer is not a free
operation in this model; no such mutable routing state is retained.

Strengthen the product invariant as follows:

1. Nonempty blocks form a prefix. Every nonempty block except possibly its
   last block is full; that last block contains one to four records.
2. Every exact key in block `i` is strictly smaller than every exact key in
   a later nonempty block. Exact keys are globally unique.
3. Every block, including empty blocks, is in the accepted local family.

**Theorem.** This family has capacity `4B`, requires no persistent length,
per-block count, boundary key, routing directory or selector, and supports
exact lookup in `O(log(B+1))` block decodes. Every legal insert/delete has
a sequential implementation preserving the invariant, with at most
`5B-3` surviving-record relocations between physical cells when the two
local controllers are composed as below. An ordinary remove/insert API
composition instead has the explicitly charged bound `6B-4` when both
transfers through a carried-record temporary are counted. Both are `O(B)`.
Value replacement changes no layout.

Thus the logarithmic lookup statement is **not** paired with a two-global-
move claim. The dense ordered invariant itself has an `Omega(B)` movement
lower bound, proved in Section 6. The local two-relocation theorem remains
useful as a bounded-cost component of the cascade.

## 2. Queries, repeated residues and capacity discovery

Decode a block's at most four exact keys and derive their maximum. Treat
an empty block's comparison result as a formal `+infinity`. This is an
emptiness branch, not a reserved residue/key value; the maximum native
integer residue therefore causes no sentinel collision.

The resulting maxima are nondecreasing. Binary-search for the first block
whose maximum is at least the requested **exact key**. If no such block
exists, or it is empty, the key is absent. Otherwise examine that block's
decoded exact keys. If it contains the key, return a borrowed reference to
the associated native value; if it does not, the key is absent everywhere.
Earlier blocks have smaller maxima and later blocks have minima strictly
larger than this block's maximum. This proves exact negative queries and
duplicate detection, not only successful lookup.

Two homes of the same residue are distinct adjacent keys in the ordering.
They may occupy the same block or consecutive blocks, but searching their
full decoded `(q,h)` keys needs only **one** final candidate block. The
home label is already available from the local decoder; no additional
persistent field is introduced by choosing this stronger order.

If only the weaker nondecreasing **residue-range** invariant is desired,
binary-search the first derived residue maximum at least `q`, then inspect
that block and its immediate successor for the requested home. When `q`
exists, the first block found contains its first occurrence. If its other
home lies later, it must lie in the next block: a skipped intervening full
four-record block would have to consist entirely of `q`, whereas only two
distinct exact keys have residue `q`. The full-prefix invariant excludes
an intervening empty/partial block. This proves the originally proposed
two-candidate rule, including exact misses. The stronger exact-key order is
used below because it makes the same proof and algorithms simpler.

Occupancy is derived from the four occupied/empty cells. The predicate
"block is full" is true on a prefix, so binary-search obtains the first
nonfull block `f`, or `f=B` when all blocks are full. Likewise "block is
nonempty" is a prefix predicate, so the last nonempty block `l` is found
by binary search. No persistent `n`, occupancy counter, last-block pointer
or retained maximum is needed. `B` remains the fixed allocation parameter.

## 3. A charged cross-block transfer lemma

Let a donor block `S` contain exact key `x`, and let a recipient `D` have
at least one vacancy and not contain `x`. The local certificate provides:

- A deletion plan for `S`: remove `x`, then perform at most two ordered
  survivor moves into vacant cells, obtaining selected state `S'`.
- An insertion plan for `D`: perform at most two ordered survivor moves
  into vacant cells, then place `x` into the resulting empty target cell,
  obtaining selected state `D'`.

The plans depend on decoded exact identities and positions, not payload
contents. Compute both plans from the old states. They can be composed in
this precise order:

1. Execute only the recipient insertion plan's old-survivor moves. Its
   designated cell for `x` is now empty.
2. Transfer the donor's unchanged native `x` record directly into that
   recipient cell. The donor's former cell becomes empty.
3. Execute the donor deletion plan's old-survivor moves. Its assumed
   initial deletion vacancy now exists exactly where required.

The blocks are disjoint, so the first stage cannot invalidate the donor
plan, and the last stage cannot invalidate the recipient. At completion
both are selected states with exact payload association. The cost is at
most `2+1+2=5` surviving-record cell relocations. Some ordinary intermediate
states need not decode as completed block states; no query, borrower or
crash-recovery observation is admitted during this sequential composition.

This fused composition uses two fixed-size local plans and current block
indices. It does not need an explicit fifth cell or an owned carried
survivor value. A language-level move expression can of course use ordinary
register/expression temporaries; this is not an assembly-copy-count claim.

Alternatively, a direct composition of existing high-level `remove(x)`
and `insert(x)` methods holds one owned unchanged record outside the blocks
between calls. Charge that temporary as one native record, and charge its
cell-to-temporary and temporary-to-cell transfers separately. That version
uses at most `2+1+1+2=6` survivor transfers per boundary. The extra transfer
must not be hidden by reporting only endpoint positions. The fused method
is a proof-level controller composition here, not a claim that the existing
Rust prototype already implements this ordered variant.

The original user's incoming new value or removed return value may also
remain owned by the outer operation while the cascade runs. This is a
separate native-value temporary: the plain API version can therefore have
one carried survivor plus that one input/return object simultaneously.
The fused version needs only the input/return object. Fixed metadata plans
are additional constant temporary storage; there is no persistent history.

## 4. Insertion: move the vacancy left, then insert

First perform exact duplicate lookup. If the key is already present, a
put/replace operation returns its actual old value and replaces that value
in place; the representation and order are unchanged. This succeeds even
when the structure is full. A distinct-key insert instead returns its
declared duplicate result without a layout change.

For an absent key, derive `f`. If `f=B`, reject the insertion and return
the supplied value unchanged, with no mutation. Otherwise let `j0` be
the lower-bound block obtained from derived maxima, taking `j0=B` when
every nonempty maximum is smaller than the new key. Set

\[
j=\min(j_0,f).
\]

The `min` is essential. Appending a largest key must fill an existing last
partial block, rather than start a new block after it.

For `i=f-1,f-2,...,j`, transfer the **maximum exact key** from block `i`
into block `i+1`, using the cross-block lemma. Then insert the user's new
record into block `j` with its local insertion controller.

Before each boundary step, its donor is full. The recipient initially is
the old first nonfull block, or is the previous donor now containing three
records. Hence every requested local transition is legal. Removing a donor
maximum and adding it to the next block preserves ordered ranges: that key
is at least every donor survivor and is less than every old recipient key.
At the end, blocks `j,...,f-1` are full, block `f` has increased occupancy
by one, and the empty suffix is unchanged.

For the final insertion, all keys before `j` are smaller than the new key.
If `j` was full, its old maximum was moved to the next block and is at
least the new key; because the new key is absent, equality of exact keys
does not occur. The next block's minimum is therefore larger than the new
key. If `j=f`, there is no later nonempty block that could violate order.
Thus the final local insertion preserves every invariant.

There are `f-j` boundary steps and at most two final local survivor moves:

\[
 T_{insert}\le 5(f-j)+2\le5B-3.
\]

For the ordinary carried-record API composition, replace `5` by `6`, giving
`T_insert<=6B-4`. The placement of the user's genuinely new record is not a
survivor move and is charged separately as one requested-record placement.

## 5. Deletion: move the vacancy right

If exact lookup fails, return the absent result and leave all blocks
unchanged. Otherwise let `j` contain the requested key and derive the last
nonempty block `l` before mutating. Remove the requested exact record using
the local controller, preserving its actual native value for the return.

For `i=j+1,...,l`, transfer the **minimum exact key** of block `i` into
block `i-1` using the cross-block lemma. Every recipient has a vacancy;
every donor is nonempty. For a nonfinal donor it is full before its step.
The donor minimum exceeds every old recipient key and is smaller than
every donor survivor, so ranges remain ordered. Each intermediate three-
record block is filled by the next transfer. The former last block loses
one record and becomes partial or empty. Thus the full prefix and empty
suffix are restored at completion.

The internal transfers do not replace the user's return value with the
last displaced record: they only relocate surviving exact key/value pairs.
The original requested record remains the unique removed record. The cost
is at most two initial local survivor moves plus five per boundary:

\[
 T_{delete}\le2+5(l-j)\le5B-3,
\]

or `6B-4` for the ordinary carried-record composition. Returning the
requested deleted native value is a separate requested-record transfer.
Deleting the sole record, deleting from the last partial block, and making
the previous partial block empty are included. Value replacement preserves
keys and therefore incurs none of this cascade.

Empty initialization satisfies the invariant. Insertion/deletion closure
and the query proof establish every finite legal sequential history. A
valid completed snapshot can be checked by decoding every block, validating
the full-prefix shape and comparing adjacent nonempty exact-key ranges;
the strict order also establishes global uniqueness. That recovery check
uses `O(B)` block decodes and constant running boundary metadata. It does
not make interrupted moves crash recoverable.

## 6. The linear movement is necessary for this dense ordered family

Take `4B-1` distinct residues, with arbitrary fixed homes, and list their
exact keys in increasing order as `x1,...,x(4B-1)`. In any state satisfying
the invariant, block `i` (one-indexed) contains exactly global ranks
`4i-3,...,4i`, except that the last block contains its final three ranks.
Internal physical permutations do not change this membership statement.

Insert a new exact key smaller than every old key. At capacity `4B`, every
block must be full. Each old key's global rank increases by one. Therefore
the old keys

\[
x_4,x_8,\ldots,x_{4(B-1)}
\]

must move from their old block into the next block. These are `B-1` distinct
surviving identities, so at least `B-1` cross-block relocations are necessary
for this single insertion, regardless of the within-block decoder or
permitted internal layout choices. The residue universe needs enough
distinct elements for this example; an unbounded ordered universe does.

Combined with the construction above, worst-case update movement for this
**dense globally ordered block-range invariant** is `Theta(B)`. This is not
a general lower bound against sublinear lookup, all implicit structures or
all layouts. Improving the local 79-state controller alone cannot remove
these forced block crossings while that invariant remains intact.

## 7. Concrete next search target

The baseline now presents two rigorously separated choices: the unordered
product has constant update movement and linear discovery; the dense
ordered product has logarithmic discovery and necessarily linear worst-case
movement. To improve both, change a hypothesis responsible for the crossing
witness: introduce explicitly charged slack, use a paid routing structure,
or construct another searchable orbit with a different membership/order
invariant. The next result must account for exact misses, repeated residues,
boundary changes, temporary native values and recovery entry. This note
does not claim that such an improved orbit already exists.
