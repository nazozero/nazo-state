# Independent proof review of the ordered block product

Issue #26. Reviewed source: `../orbits/ORDERED_PRODUCT.md`, SHA-256
`b6ef7c7952d30cbad3e99910d1cd2f48cd97ec7c9828bf885dffd9a786beb6ce`.
Disposition: **accepted as a proof-only composition in its stated sequential
model**. No ordered-product code, search, benchmark or new test was run in
this review. The already accepted local 79-row certificate is the premise.

## 1. Search invariant and exact misses

The strong order is lexicographic on decoded exact `(q,h)` identities. It is
not physical sorting of the four slots inside a block. Each nonempty block's
maximum is obtained from its local decoder; strict inter-block ranges make
these maxima increasing. The formal infinity for an empty block is an
emptiness branch, so it cannot collide with a maximum-valued native residue.

Lower-bound search selects the first maximum at least the requested exact
key. Earlier blocks have smaller maxima; later nonempty blocks have minima
larger than the candidate's maximum. Hence one final block decides both hits
and misses. The two homes of a repeated residue are ordinary distinct keys
in that order; no origin bit is stored by using their decoded home transiently.

The weaker residue-only version also has the stated two-adjacent-block bound.
An occurrence beyond the immediately following block would force a full
intervening block to contain four copies of that residue, while globally only
its two exact homes can exist. The dense full-prefix/one-partial/empty-suffix
invariant is essential to exclude a skipped nonfinal partial or empty block.

Fullness and nonemptiness are monotone prefix predicates, so first nonfull
and last nonempty discovery use binary search on four-cell occupancy checks.
They do not require a stored logical length, per-block count or boundary key.
The fixed allocated block count `B` remains structural capacity metadata.

## 2. Fused cross-block transfer

The donor and recipient plans are computed before either block changes. The
recipient insertion plan's survivor moves depend only on its old identities
and vacancies; they are executable before the incoming record is placed.
They leave exactly the designated incoming cell vacant. The donor record
has not changed because the blocks are disjoint.

Transferring that unchanged record directly into the designated recipient
cell both finishes the recipient's intended state and creates the donor's
specified deletion hole. The donor's remaining survivor moves are now
executable exactly as in its certified deletion plan. They cannot disturb
the recipient. Full identity and opaque value association are preserved even
when equal residues or rank renumbering occur: the plans identify surviving
exact records before mutation, not by newly recomputed partial ranks.

Thus the cost is at most two recipient survivor transfers, one inter-block
transfer, and two donor survivor transfers: **five actual cell relocations**.
No fifth persistent cell or separately owned carried survivor is necessary.
Ordinary register/expression temporaries are not claimed absent, and no
assembly-level memcpy count is inferred from the mathematical transfer count.

The alternative high-level remove/insert composition correctly charges six:
four local survivor transfers plus cell-to-owned-temporary and
temporary-to-cell for the carried survivor. During insertion the user's new
value also remains owned outside the structure; during deletion the original
requested return value remains owned there. The plain API composition can
therefore hold two outside native values simultaneously. The fused version
needs only that input/return object plus fixed metadata plans.

This reasoning requires exclusive sequential observation. Intermediate
recipient/donor layouts are not asserted to be decodable or crash recoverable.
It does not itself establish panic rollback, concurrent publication or stable
borrowed addresses through the cascade.

## 3. Insertion and deletion boundary cases

The insertion target `min(lower_bound_target, first_nonfull)` is correct and
necessary. If the new key is larger than a current last partial block's
maximum, using the first empty block instead would violate the dense prefix.
Clamping inserts into that existing partial block. It also handles the wholly
empty structure. Duplicate lookup precedes the full-capacity rejection, so a
replacement still succeeds at capacity and returns the actual old value.

Moving the vacancy left by transferring each full donor's maximum is legal:
the first recipient is nonfull, each later recipient is the previous donor
with three records, and every donor is still full when selected. The moved
maximum lies above its donor survivors and below every old recipient key.
Final insertion preserves neighboring ranges by the lower-bound property.
The last partial occupancy increases by one; all earlier nonempty blocks
remain full, including when that last partial becomes full.

For deletion, remove the requested identity first and retain its native value
for the final return. Each subsequent donor minimum fills the previous block's
vacancy and leaves the next deficit. The minimum is larger than every old
recipient key and smaller than all remaining donor keys. The last nonempty
block loses one record and can become partial or empty. The sole-record case,
deletion in the last partial block and deletion from a completely full region
are all covered. Carried records are surviving identities; none replaces the
original user's return value.

The bounds `5(B-1)+2=5B-3` and `6(B-1)+2=6B-4` count surviving native transfers.
The placement of the genuinely new record or extraction of the requested
deleted record is a separately charged operation-boundary transfer. The
statement does not equate these counts with only final endpoint differences.

## 4. Lower bound and its exact scope

With fixed physical block order, a dense ordered state containing `4B-1`
distinct increasing exact keys has uniquely determined block memberships:
four successive ranks in each full block, then the final three ranks. Insert
a new smallest key. Old ranks `4,8,...,4(B-1)` become ranks `5,9,...,4(B-1)+1`
and must enter the next block. This forces `B-1` distinct surviving identities
to cross physical block boundaries, irrespective of their allowed local
permutations.

The witness proves `Omega(B)` for this dense fixed-order invariant, matching
the constructed `O(B)` cascade. It does not prohibit a searchable representation
with slack, an explicitly paid directory, another block order encoding, or a
different global membership invariant. Uncharged reinterpretation of physical
block indices would change this model. The unordered product's two local
survivor-transfer upper bound is therefore not being combined with the ordered
product's logarithmic lookup to invent a stronger unproved result.

Completed-state recovery by local decoding and adjacent-range/full-prefix
validation is `O(B)` with constant running boundary metadata. Strict range
order establishes global exact-key uniqueness. This is a completed-image
validity argument, not a durable snapshot or interrupted-update protocol.

No correction to the reviewed proof is required. The ordered construction is
a rigorously costed baseline composition using familiar ordered-block search
and cascade ideas; its stage remains mathematical proof, separate from the
already executed unordered prototype.
