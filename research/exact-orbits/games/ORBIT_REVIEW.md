# Independent review of the 79-row vacancy family and block prototype

Reviewer: Issue #26 independent certificate/checker subtask.
Reviewed sources: `../orbits/RANK_TWO_THEOREM.md`, the fixed 79-row candidate,
`check_rank_two_vacancy.py`, the explicit successor certificate,
`rank_two_family.rs`, `rank_blocks.rs`, and `verify_rank_rust.py`.
Also read the fixed #16 `RANK_MODEL.md` and `RANK_THEOREM.md` statements used
for lifting and the one-relocation obstruction.

## Verdict and concrete findings

The strengthened construction is correct within its stated sequential model:
arbitrary ordered residue universes, four slots per independent block, two
hidden home labels, all occupancies, repeated residues, no stored home bit,
and at most two surviving record transfers **into vacant slots** per update.
The arbitrary-B product proof preserves full capacity 4B without a per-block
input concentration restriction. It pays linear global lookup/absence scans.

The significant cost distinction has been correctly repaired: the older
74-row family bounded changed endpoint identities by two but sometimes needed
a two-record swap and three transfers. The 79-row family excludes those
exchange cycles, and the current native implementation has no swap fallback.
That distinction must remain in summaries of the two retained results.

Two source/document details encountered during review were already corrected:
the current core uses fixed-size stack arrays rather than the earlier small
temporary Vecs, and the theorem explicitly calls `Option::None` a semantic
canonical empty, not a byte-wiping guarantee. I found no remaining correctness
defect in the stable fixed-array core.

## Independent finite-to-unbounded argument

The checker verifies a whole normalized representation family, not one layout
per dictionary. It checks normalized ranks are consecutive, exact keys do not
repeat, visible residue-rank arrays decode uniquely, and empty is selected.
It independently reconstructs the concrete pullback over four residue labels
and all legal insertion/deletion endpoints. Its position comparisons use
unchanged concrete exact keys, so a rank shift is not miscounted as a move.

For any legal insertion, the old block contains at most three records. The
old residues plus the requested key therefore involve at most four distinct
residues. Map that union increasingly into four finite labels, obtain a
certified successor, and invert the mapping. Deletion uses only residues in
the old four-record block. The family depends only on used-residue ranks,
and physical source/destination positions are invariant under that relabeling.
The vacancy/no-cycle property is also invariant. Consequently the concrete
finite certificate suffices for arbitrary ordered universes and arbitrary
operation histories; it is not an extrapolation from finite timings.

This reasoning includes a new minimum, a new maximum, every interior insertion
gap, another home of an already present residue, and deletion of the last home
of the smallest residue. The latter can renumber every survivor without moving
one physically. Queries for external absent residues and full insertion
rejection retain the layout and need no five-label state transition. An atomic
full-table replacement of one key by a new different key is a different
primitive and is not being inferred from these update bounds.

The inherited one-move obstruction requires exactly this **uniform
rank-equivariant inductive family** hypothesis. The accepted family has that
hypothesis, so the four-slot one-versus-two threshold is sharp. It remains
incorrect to transfer that lower bound to arbitrary numeric decoders, arbitrary
history-sensitive representations, or an unrestricted larger region.

## Why the two-transfer promise is physically executable

Each moved survivor determines an edge from its old slot to its new slot.
Injective old and new placements give indegree/outdegree at most one. Fixed
survivors cannot occupy a moved survivor's target. With at most two moved
survivors, a directed cycle can only be a two-record exchange, which is
explicitly excluded. Every remaining component is a path ending at an empty
slot after the requested erasure, or at a pre-existing insertion hole.

Execute each path backward from its hole. Each survivor moves to its final
position once. Only afterward place the new record. The explicit 1,704-edge
certificate includes the ordered vacant-slot moves and the exact old-value
source for deletions; its checker simulates each transfer and rejects occupied
destinations, repeated movement of a survivor, omitted requests and wrong
return-value sources. Thus this acceptance gate checks executable transfers,
not just the cardinality of an endpoint difference.

The bound concerns abstract cell-to-cell record transfers. It does not measure
machine instructions, compiler-created transient registers, bytes copied, or
cache-line traffic for an arbitrary native V. Those costs are not assigned zero.

## Native identity and returned values in the current Rust code

`Entry<V>` contains only residue and V; `Block<V>` contains only four Options.
The rank table is immutable code data shared by all blocks. A temporary plan's
home labels and source indices are not persistent representation fields.
No decoder or placement choice inspects V, and no Clone/Copy bound is imposed
on V. `get` returns a borrowed `&V`.

The main identity hazard would be comparing independently normalized before
and after key IDs. The implementation avoids it: `keys()` first recovers actual
`(u64 residue,home)` identities, then `plan()` codes old survivors against the
**target** residue context. The deleted key is omitted; a new key gets one
distinguished source 4; all other target keys map to their exact old source
positions. Thus repeated residues and shrinking/expanding rank sets do not
reassign values to another key.

`apply()` derives at most two pending source/destination edges. It only executes
an edge whose destination is currently empty, then marks that edge complete.
The vacancy proof guarantees progress; clearing the old source makes the next
edge of a length-two path executable. There is no retained temporary survivor
or cycle fallback. Replacement uses `mem::replace` at the located exact key;
removal takes the requested native value before vacancy repair; full insertion
failure returns the supplied value unchanged. Missing operations preserve the
array. All mutation requires exclusive `&mut self`; stable references across
concurrent relocation are not claimed.

## Cartesian product: no hidden routing or capacity exception

The global invariant is the product of local valid families plus absence of
duplicate exact keys across blocks. Each local decoder is independent of other
blocks. A residue may occur in different blocks with different homes and
different opaque values without ambiguity.

`locate()` establishes global absence before choosing any nonfull block. When
total occupancy is below 4B, such a block exists. Its local theorem accepts
every requested absent exact key, without restricting that key to a hash bucket
or a residue class. Deletion/replacement touches only the unique located block.
This proves total capacity and movement locality, with all other block images
unchanged. It does **not** prove global read isolation: locating and absence
checking read other blocks and currently cost O(B).

`Table`'s fixed Vec length/capacity describes the physical region, not mutable
home counts. Resizing that Vec can relocate all live records and lies outside
the fixed-B bound. Initialization creates 4B semantic empty cells. Completed
valid-image recovery must decode every block and check global exact-key
uniqueness with charged comparison/scratch work. No raw-byte Option persistence,
torn-image repair, WAL ordering or concurrent publication follows.

## Targeted native checks performed for this review

The independent script `audit_rank_targeted.py` first parses the Rust constant
and confirms it contains exactly the accepted 79 certificate rows. It then
drives the stable native executable through nine specific counterexample
attempts, without rerunning the broad 8,190-request matrix:

* Delete the smallest residue so every surviving rank changes.
* Insert a new minimum with residues near `u64::MAX`.
* Insert the opposite home of the same `u64::MAX` residue.
* Replace its opaque value and verify the returned old value.
* Reject a full-table insertion of an absent maximum residue.
* Query and remove an absent opposite home.
* Execute two survivor moves into two distinct holes.
* Execute a length-two movement path backward from its hole.

The oracle re-decodes the resulting visible array and checks exact key/value
association, returns, survivor endpoint movement, and reported transfer count.
The last two cases both require and execute exactly two transfers; no temporary
survivor is reported. All nine passed with Rust 1.100.0, Edition 2024 and
warnings as errors. The source, Rust table, candidate, binary, checker and output
hashes are recorded in `rank-targeted-review.json`.

The final narrow source revision declares `FAMILY` as static storage and uses
`for &exact in &FAMILY`, borrowing the shared table and copying one four-byte row
at a time rather than materializing the 316-byte array per plan. The targeted
parser explicitly checks the static declaration. The same nine cases were
replayed after this revision; their output transcript is unchanged, and the
receipt now binds the final source, table and binary. The original larger
product-history receipt is not reattributed to this new binary.

These targeted checks supplement the reviewed complete certificate and proof;
they are not presented as the arbitrary-universe proof or as a hardware
performance measurement. No worldwide originality or production-engine claim
is added by this review.
