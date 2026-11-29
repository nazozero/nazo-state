# Owner permutations as future-routing information

Issue #34, fifth round. This note connects the #26 closed physical family
with the future-sufficient projection in `FUTURE_REFINEMENT.md`. It does not
claim to invent permutation encoding, pointer comparison, or hash
quotienting. Its project contribution is an exact native-identity bridge
that moves decoding out of the ordinary query path and gives a new
physically priced route/filter experiment.

## 1. Why native addresses change the applicability of the old family

The accepted #26 theorem at
`9ab062fb5cf074a67ec35a49772ce7c636f48e9d`,
`research/exact-orbits/orbits/RANK_TWO_THEOREM.md`, supports four exact
`(residue, hidden_bit)` identities over every totally ordered residue
universe. A live physical cell stores the residue and its unchanged opaque
payload. The 79-row decoder recovers the hidden bits from the joint
arrangement, and every legal insert/delete has a successor with at most
two surviving direct transfers into vacancies.

Use each **nonzero, distinct live native-node address** as the residue.
Use its extra future hash bit as the hidden bit. The opaque payload is the
node's ordinary fingerprint tag associated with the owning Box handle.
The pointer word is already physically present; a duplicate residue word
is unnecessary. Reading and ordering an address does not dereference it
or reconstruct a pointer from its integer representation.

The native node must be non-zero-sized, as it is here because it contains
a hash and link in addition to key and value. Empty slots use zero in the
planning arrays. Distinct live Box allocations supply distinct addresses;
address reuse after an owner is removed is permitted because every
operation decodes the current family before changing it. Concurrent reuse
and reclamation need an independent lifetime protocol.

This avoids a restriction that would arise from using fingerprints as
residues: arbitrarily many full keys can share a tag or even the full hash,
but their live node addresses remain distinct. Full-key equality is still
checked after the ordinary query filter, so no exact collision semantics
are weakened.

## 2. The four-owner bridge

**Theorem 7 (closed native pointer route family).** In each fixed quartet
of owner slots, the inherited family can encode one arbitrary independent
future bit for every live native node, at every occupancy zero through
four, without an additional persistent bit field or a reserved slot.
An insert/delete moves at most two surviving owner/tag associations,
directly into vacancies. Six independent quartets give the same bound per
local insertion/deletion at full capacity 24.

**Proof.** Distinct live addresses form a totally ordered residue universe.
Every required address/bit set is a legal instance of #26's theorem;
restricting to distinct residues cannot invalidate its closure because all
successors preserve the same exact survivor residues. Move each tag along
with its owner as the opaque payload. The pointer remains the same native
address and no value is copied. For a product, choose any nonfull quartet;
its arbitrary-residue/arbitrary-bit theorem accepts the new owner. Removal
acts in its containing quartet. The other quartets remain unchanged. QED.

The accepted family's unique-address subfamily has 46 normalized states:
one empty, two singleton, six two-owner, thirteen three-owner and twenty-four
full states. All 16 independent full-quartet bit assignments are covered;
some have multiple legal permutations. The helper retains the complete
79-row/316-byte inherited table for straightforward source attribution.
It does not introduce another mutable decoder selector.

The family's low-occupancy positions matter: a zero-bit singleton occupies
slot 3 and a one-bit singleton slot 2. Arbitrary physical slot placement is
not an admitted state while the encoding is active. After its hidden bit
has been consumed, a deliberate transition to a free-placement family may
stop enforcing this invariant; that state must not subsequently be passed
to the active family's decoder without re-encoding.

**Four is the smallest full-capacity group for this permutation-only
information contract.** Fix the live pointer multiset in a full `m`-slot
group and hold every other physical field fixed except its associated
permutation. There are only `m!` distinct arrangements, but independent
one-bit labels have `2^m` assignments. Therefore `m!>=2^m` is necessary.
It fails at `m=1,2,3` and holds at `m=4`; the inherited construction supplies
the nontrivial dynamic closure at four. This lower bound excludes spare
fields, non-permutation pointer tagging, and other accessible encodings.

## 3. Query and split need different observations

An ordinary lookup still compares the explicit compact tags, follows the
matching owner slot and checks its cached hash/full key. It need not decode
the implicit future bit. Thus the expensive rank/permutation controller is
absent from the regular query path; moving a tag with its owner keeps the
arithmetic correspondence exact.

At a capacity split, the implementation already reads all main owner words
to transfer their Boxes. Their values now also supply the comparison/rank
information needed to decode the hidden route bits, without accessing
native nodes. This is not literally zero decoding work: comparisons,
branches/table accesses and mutation planning remain real CPU operations.
The benefit to test is an eliminated native hash dependency, not a claimed
elimination of all instructions.

For one concrete schedule, let the current directory use low `b0` bits of
a `w`-bit hash, with `b0+16<=w`. Encode bit `h[b0]` implicitly and store
the explicit fifteen-bit tag
`h[b0+1 .. b0+16)`. At the first doubling, owner permutation supplies the
new route bit while all fifteen explicit tag bits remain outside the new
directory address. Thus that first split preserves the full explicit
negative-filter width. Later splits can consume the explicit tag window;
at total age `d>=1` its remaining effective width is `16-d`, until the
stored route information is exhausted. Initial age zero also has fifteen
explicit filter bits; the hidden bit is not used for ordinary filtering.

After the first split, the hidden bit is constant within each child tile
and adds no remaining information. The minimal controller may switch those
tiles to free placement. Replenishing another independent hidden bit later
requires a new source of information, such as a native cached-hash read;
the pointer family does not create unknown hash bits.

The filter schedule is a separate experimental variable from the encoding.
A free-placement control can read native hashes once at the first split
and reset its tag origin, obtaining the same later filter width. Starting
from an empty map exposes the first implicit split at only the initial
small capacity; later large-table filter differences do not prove that
pointer encoding was necessary. The relevant comparison therefore includes
a preallocated large map followed by one split, together with the full cost
of building and maintaining that representation before the split.

## 4. The compulsory explicit control

The current 64-byte header has 48 tag bytes, an 8-byte overflow owner and
one 8-byte scalar field. Twenty-four explicit one-bit homes fit in that
last field. Replacing the old spill count with those bits keeps both the
explicit and implicit variants at the same 256-byte tile footprint.
Derive or scan the spill count consistently in both variants.

Consequently the one-bit pointer construction has **no current cache-line
capacity advantage** over the packed-field control. Its implicit bits cost
rank decoding and local owner/tag movement; the explicit field costs bit
updates and preserves free owner placement. Both avoid the same native
hash reads at the first split. An implicit victory cannot be inferred
from the information theorem, and losing to the packed control is a
meaningful result rather than a reason to hide that control.

The two-owner movement bound is specific to the dynamic encoding. It does
not assert optimal bytes, generated instructions, cache transfers, or
coherence. The compact header may be shared by many mutations, and a
two-owner local update still rewrites its corresponding lanes there.

## 5. A larger physical-family capacity theorem

The pointer bridge is not intrinsically limited to one bit. The next
construction separates static information capacity from cheap dynamics.

Let `m` fixed owner slots contain `n<=m` distinct live native addresses.
Their order-preserving labels are `0..n-1`; each must carry `b` independent
future bits. No extra persistent fields are permitted. The number of
physical injective placements is

`P(m,n) = m!/(m-n)!`.

**Theorem 8 (uniform permutation capacity).** There exists a uniquely
decodable placement family representing every independent `b`-bit label
assignment at **every occupancy** `0<=n<=m` if and only if

`m! >= 2^(b*m)`.

Therefore the maximum integer number of bits per live owner under this
contract is `floor(log2(m!)/m)`.

**Necessity.** At full occupancy there are only `m!` permutations and
`2^(bm)` independent assignments.

**Sufficiency.** The first `n` factors of the decreasing sequence
`m,m-1,...,1` have geometric mean at least that of all `m` factors.
Consequently

`P(m,n)^(1/n) >= (m!)^(1/m) >= 2^b`,

so `P(m,n)>=2^(bn)` for every `n>0`; the empty state is unique. Encode the
bit labels of the addresses in sorted-address order as an integer
`M<2^(bn)`. Enumerate all injective placements lexicographically and choose
placement rank `M`. Its inverse rank recovers the exact bit labels. QED.

A concrete rank/unrank uses the source label order. For label `j`, choose
one of the `m-j` unused physical positions; its mixed-radix digit is that
position's rank among unused positions. The mixed-radix range is exactly
`P(m,n)`. No full key or native payload need be read to rank the addresses.

**Dynamic closure, with a weaker movement bound.** Before insert/delete,
decode the current labels; include the incoming record's known future bits
or remove the requested owner; then encode the new set. This yields a
correct successor and changes the positions of at most `m-1` surviving
owners. It need not give two moves, an acyclic transfer plan, or a cheap
finder. The owner movement graph consists of paths and cycles. Paths run
backward into vacancies; cycles need a temporary handle, so a length-`ell`
cycle can take `ell+1` source-level handle transfers. Header tags move with
those handles. Temporary CPU/register/stack work is charged.

For `m=24`, `log2(24!)` is approximately 79.04, so three independent bits
per owner fit at all occupancies, using 72 bits at full capacity. This
extends beyond the one-bit quartets without assuming an efficient dynamic
controller. The smallest full-capacity m admitting three independent bits
per owner is **20**: `19!<2^57` and `20!>=2^60`; the decreasing geometric
mean also makes full-capacity eligibility monotone in m. `24!` fits in
u128, but integer division, rank construction,
address sorting and permutation execution are not free machine operations.

The **naive per-owner explicit field** needs nine bytes for those 72 bits,
one more than the eight currently spare header bytes. This is not a
necessary layout disadvantage. The concrete control in
`GROUPED_ROUTE_CONTROL.md` groups owners into eight physical class blocks
and stores eight five-bit counts, only **40 bits**. It fits in the same
64-byte header and full 256-byte tile, retains all fifteen explicit query
tag bits, and has complete insertion/deletion controllers with at most
seven/eight surviving direct vacancy transfers. Thus a fifth line is not
required even at full 24-owner capacity. Smaller fingerprints and other
occupancy-sensitive codes remain additional possible controls.

For example, at occupancy at most 21, three bits per live owner fit in
63 bits if their association can be decoded from charged occupancy state.
Hence the physical crossover cannot be assessed from the full-24 endpoint
alone: the actual load distribution and transitions matter.

The larger construction and the grouped count control are implemented in
the standalone `theory/permutation_window.rs`, with u128 rank/unrank and
native ownership. The final verifier enumerates 125,672 injective layouts
independently, checks 72 capacity models and 100,008 packed-prefix count
vectors, and executes 20,000 native operations per family. Its recorded
permutation trace reaches 23 changed survivors and 29 executed transfers;
19,903 of its 20,000 operations exceed two survivor changes. The grouped
trace reaches the proved seven/eight bounds without cycles. Exact counts
are in the source-bound receipt and depend on the allocator's address
order. These are verification observations, not CPU timings or a general
performance conclusion.

The source also contains an optional matched local timing harness. Its
execution evidence is recorded separately by the experiment runner. It
does not implement the larger family as a complete global dictionary.

## 6. Implementation and independent validation

`prototype/src/pointer_orbit.rs` contains only address-order planning and
the copied immutable family. It returns at most two ordered
source-to-vacancy transfers and the incoming slot separately. It neither
owns nor dereferences nodes. The caller must apply every move to the actual
owner and its tag under exclusive access.

The independent helper checks cover:

- 321 admitted states over five distinct nonzero address labels, including
  very small, aligned and near-maximum numeric addresses;
- all 1,970 legal insert/remove requests from those states;
- all sixteen independent bit assignments for four fixed live addresses;
- 2,000 operations using actual Box addresses, deletion and possible
  allocator address reuse, checking exact live identity after every step.

The helper's finite checks complement the inherited arbitrary-universe
proof. They do not prove a concurrent pointer protocol, validate a
complete-map growth implementation, establish novel global priority, or
measure physical performance. The source-bound receipt records the actual
Rust 1.100.0 / Edition 2024 invocation.
