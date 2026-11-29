# Preserved failures and scope corrections

## F1: a full cycle of positive continuation counts

Found by independent same-team review after the C2 source freeze. The C2
`hash_slot` and `get_hashed` loops stopped only on a zero crossing count.
A table can have slack yet every crossing count can be positive.

Minimal two-cell witness (capacity four descriptors per cell, resize threshold six):
1. Insert five keys whose home is cell 0: four stay there, one goes to cell 1.
2. Delete three keys resident in cell 0.
3. Insert four distinct keys with home cell 1: three fill it, one crosses to cell 0.

There are six records, four in cell 1 and two in cell 0, and P0=P1=1.
A missing key has no zero certificate and C2 would loop forever.

Correction: both exact-hash discovery and public reads inspect at most one full
cycle and return absent on reaching their start again. Insertion still has a
free-cell guarantee from the load bound. Regression tests cover all three
generic representations and both exact-word representations. Original C2
source is preserved in Git, with the first timings marked historical only.
The corrected source is rerun, including the same performance matrix.

This illustrates why exact local certificates do not automatically supply a
global terminating search: a nonzero count means some route continues, not
that this query has an unbounded valid continuation.

## F2: unnecessary recovery of a hash bit

When full Key is already stored in an owning record, exact equality decides the
query. If routing depends only on q=hash>>1, storing/recovering the omitted hash
bit is unnecessary. ResidueMap discards that bit, retains exact keys, and
embeds the same continuation flag without any permutation decode or movement.
A comparison only against full-64-bit ExplicitMap would omit this stronger
control. See theory/ORBIT_HARDWARE.md for the representation-level proof.

The next exact-u64-key candidate instead stores q=key>>1 in the cell and only
V in the Box. Here q cannot distinguish keys 2q and 2q+1; the home bit carries
real logical identity. This is a genuine restricted key tier, not a claim that
the original generic-key failure has disappeared.

## F3: metric transport does not solve weighted finding

See theory/METRIC_MOVES.md for the unequal-value-size line/ultrametric
counterexamples and the q=3 fixed-K nearest-anchor finder obstruction.
Neither refutes all geometric indexing or all implicit representations.

## F4: legal certificate images need not be byte-for-byte reachable

The regional certificate family permits arbitrary inactive u64 words except
that an empty region's first word is the canonical Boolean. Keeping such words
after a vacancy transfer saves an eight-byte field write. Closure over this
legal family does not imply that every admitted raw image can be produced by
the controller from its initialized state.

Concrete witness: a singleton with live key 0 in slot 1, an empty owner in
slot 0, and inactive `words[0]=2`. This is a legal true-certificate state, but
every completed true singleton reachable from `new()` satisfies
`words[0] <= live_key || words[0] == 1`.

There are only three ways to enter a true singleton. Insertion into a true
empty cell leaves the dead certificate word equal to 1. Flipping a false
singleton copies its key into slot 1 and leaves the same key in word 0.
Deleting from a true pair `[x<y]` leaves x in word 0 and either x or y as the
surviving key in slot 1. Unchanged requests preserve the condition. The witness
with live 0 and dead 2 violates it, so no finite controller history reaches
that complete field image.

The represented quotient remains fully reachable: ignore inactive word values,
set the desired certificate while empty, insert the target first-pair member
that belongs in slot b first, insert the other member next, and append the
target tail in order. This constructs every legal live permutation and bit.
The legal family is closed; the quotient is fully reachable; the raw-byte orbit
is a strict subset. These are three separate claims.

No extra clearing stores were added to erase this distinction. The correction
is to state the exact model and preserve the counterexample. See
`theory/REGION_CERTIFICATES.md`, Section 1.1, for the proof and its scope.

## F5. Stable native virtual addresses do not force distinct physical frames

This counterexample concerns a missing premise in a proposed page-reclamation
lower bound, not a failure of the current map's identity or address checks.

Take two virtual pages A and B, two equal-width slots per page, and `P=2b`.
Initially all four slots are live. Delete A's second object and B's first
object, leaving x at virtual address `A+0` and y at `B+b`. Put x and y at offsets
zero and b of one physical frame F, then map **both entire virtual pages** to F.
The two surviving native virtual addresses are unchanged, their contents are
resident and directly readable, and independent writes target disjoint live
byte intervals. There are two nonempty virtual pages but only one resident
physical frame. No per-object address translation is required.

Consequently, ordinary page-granular mappings, stable addresses and resident
direct reads alone do not prove one distinct frame per nonempty virtual page.
Whole-page aliases must be excluded or handled by a stronger content/offset
argument. The private-frame theorem explicitly assumes injective backing; the
alternative same-offset theorem requires pairwise distinct native byte strings
or independent non-faulting native writes. The exact page-count ratio to a
compact layout is `N/ceil(N/k)`, equal to k when k divides N.

This quiescent mapping construction is established in the memory-compaction
design space; see [Mesh, PLDI 2019, Section 2.1](https://people.cs.umass.edu/~mcgregor/papers/19-pldi.pdf).
It pays copying, remapping and publication costs and constrains subsequent
allocation. No such allocator is implemented in this checkpoint. The detailed
proof, corrected scope and separation from the observed RSS retention are in
`theory/ADDRESS_STABILITY.md`.
