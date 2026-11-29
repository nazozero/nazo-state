# A projection that closes queries and physical repairs

Issue #34, fifth-round continuation. Frozen parents: #34
`1778a60935b851e463d02cc05b3a7b50d20b8fd3`, #26
`9ab062fb5cf074a67ec35a49772ce7c636f48e9d`, and #28
`16a49082ccec43d00c354bae1e640487ecfb5a52`.

This note derives a **restricted local representation**, not a generally
superior dictionary or a world-priority claim. Partial-key cuckoo hashing
already uses a fingerprint for membership filtering and relocation. The
repository contribution here is the explicit joint sufficiency boundary,
the complete local movement/obstruction pair, dynamic overflow maintenance,
and physical cost conditions. See the separately maintained source review.

## 1. Physical family and the information it exposes

Fix `r` owner regions, each with `c` pointer slots. Every exact record owns
one native allocation containing its full key, full cached hash and value.
A nonempty eligibility mask `E(u) subseteq [r]` specifies the owner regions
allowed for record `u`. A record placed in slot `(i,j)` must satisfy `i in
E(u)`. Native allocations do not move when their owning pointers do.

The compact region contains one lane per owner slot, in the same fixed
order. An empty lane means the owner slot is empty. A live lane stores a
projection `p(u)=(E(u), f(u))`, where `f` is a fingerprint. Full exact-key
equality, after following a candidate owner, decides identity. Neither
fingerprint nor placement class substitutes for key equality.

For the initial `r=3,c=8` prototype, 24 u16 lanes occupy 48 bytes. Each lane
has an occupied bit, three eligibility bits and twelve fingerprint bits.
One aligned 64-byte compact region also has room for an overflow head and
small scalar fields. Three 64-byte owner regions contain the 24 one-word
optional Boxes on the measured 64-bit target. Exact sizes and offsets must
be checked in Rust; the four-line claim does not cover native allocations,
outer routing, allocator metadata or another target's pointer layout.

This representation is an exact family of owner associations with a lossy
query projection. It is not a lossless encoding of arbitrary keys. Inactive
native memory is not accessed. The compact lane position itself identifies
the corresponding owner slot; no independent key-to-slot Locator is needed
inside this local family. This is a local statement, not elimination of the
outer map's routing or the projection's own update stores.

## 2. Joint query and repair sufficiency

**Theorem 1 (local sufficiency).** Suppose that:

1. Equal full keys have the same projection under the current routing
   parameters, and native equality remains available for matching lanes.
2. The compact projection determines every resident's eligibility set.
3. Lane positions and empty-lane codes determine exact slot occupancy and
   owner addresses by fixed arithmetic.
4. A relocation copies the whole projection and its owner association
   together at completed operation boundaries.

Then one compact-region image suffices to compute all local query candidate
masks, all vacancies, and every edge of the residual relocation graph. It
also suffices to maintain these predicates after insert, remove and any
legal native-owner relocation. No full-key or native-value read is needed
to discover a local legal move. Full-key comparisons are still required to
decide whether the incoming key already exists.

**Proof.** Equality of projections is a necessary condition for equality of
keys, giving a sound candidate mask and sound rejection when that mask is
empty and no overflow path remains. Occupancy identifies every vacant slot.
For each occupied slot in region `i`, decode `E`; moving its owner to a
vacancy in any `j in E` is legal. These predicates give exactly the residual
edges used below. Moving a lane together with its owner preserves the same
eligibility and query predicate at its new arithmetic address; clearing the
source preserves the occupancy equivalence. Induction gives closure. QED.

The theorem concerns the relevant local observations, not exact raw byte
reachability. Unused bytes, allocator state, and cached data inside a native
node are not identified when making a stronger whole-machine claim.

**Necessity under a projection-only finder.** Two possible residents `a,b`
can have the same filter fingerprint but different eligibility. Consider
two unit-capacity regions, with one resident in region 0 and region 1
empty. Let `E(a)={0,1}` and `E(b)={0}`. Insert a fresh record with
eligibility `{0}`. The `a` state admits one relocation; the `b` state admits
none. If the accessible compact images are identical, a finder restricted
to that image cannot both discover the first plan and reject the second.

This is an indistinguishability obstruction for the stated interface. It
does not prohibit reading the native node, using an extra eligibility
index, using the owner's physical address as a charged code, or selecting a
different family. All are representation/cost changes.

## 3. A local primal witness and a local dual obstruction

For an incoming eligibility set `E*`, start a breadth-first search with
every region in `E*` reached. If a reached region has a vacant slot, stop.
Otherwise an owner in reached region `i` with eligibility containing `j`
provides an edge `i -> j`, together with its exact source slot as a witness.
The compact region supplies every edge without chasing that owner.

**Theorem 2 (complete minimum-move local repair).** For a feasible current
main placement, the search finds an insertion path if and only if all old
main owners and the incoming record admit a legal placement in the same
regions. A shortest path moves the minimum possible number of surviving
owners and moves at most `r-1`. For `r=3`, that upper bound is two.

**Proof of success and bound.** A shortest region path has no repeated
region. Execute it backward from its terminal vacancy. Each exact
witnessed owner enters a region in its decoded eligibility set, opening
the predecessor slot; finally place the incoming owner in the first
vacancy. All pointers and lane associations move together. No owner is
cloned, and all native allocations stay fixed. A path with `ell` edges
moves `ell` old owners and uses `ell+1<=r` owner regions.

**Proof of failure.** Let `R` be the reached regions when no vacancy exists.
Every region in `R` is full. Every resident in `R` has eligibility entirely
inside `R`, or an outgoing edge would reach a new region. The incoming
record also has eligibility inside `R`. Thus the new set contains at least
`c|R|+1` records restricted to only `c|R|` slots. No reassignment, including
one outside the explored controller, can place them all. The reached set
is a verifiable saturated-cut obstruction.

**Proof of minimum movement.** Compare any feasible endpoint with the old
placement. Follow the incoming record's destination. If it was originally
vacant, zero moves suffice. Otherwise its use displaces at least one old
owner; follow an owner that leaves that region, and continue until an old
vacancy is reached. Equivalently, decompose the difference between the two
capacity matchings into alternating paths and cycles. The component
containing the incoming record gives a residual path whose edges use
distinct moved old owners. Its length is at most the endpoint's total
moved survivors. Removing repeated regions only shortens it. BFS is no
longer than this path, and its backward execution attains that length.
QED.

Within one region, existing owner slots can be preserved. Only a chosen
outgoing owner creates a hole, and the next incoming owner uses that hole.
Hence the construction does not hide intra-region compaction or a
key-to-slot Locator rewrite. It still writes both the owner and its compact
lane, including clearing the old association where necessary.

The two-move bound is tight already at `c=1`: region 0 contains an owner
eligible for `{0,1}`, region 1 one eligible for `{1,2}`, and region 2 is
empty. Inserting an owner eligible only for `{0}` forces both residents
to move one region to the right.

**Different meanings of a negative certificate.** An empty query candidate
mask excludes a key from the **main placement**. A saturated cut excludes
an **insertion plan**. These are not equivalent predicates. In particular,
an empty main mask and a saturated cut do not prove that an exact key is
absent from overflow. Overflow must be searched or excluded by a separately
charged sound filter.

## 4. Hall deficiency, exact overflow, and deletion repair

For the full local set, including overflow, define

`n(A) = #{u : E(u) subseteq A}` for every `A subseteq [r]`, and

`D = max_A (n(A) - c|A|)_+`.

**Theorem 3 (minimum overflow).** The minimum possible number of overflow
records is exactly `D`.

**Proof.** Every `A` can hold at most `c|A|` of its `n(A)` restricted records,
so at least the displayed excess must overflow. For the reverse direction,
expand each region into `c` distinct slots and apply bipartite matching.
The maximum unmatched count is the maximum Hall deficiency
`|T|-|N(T)|` over record subsets `T`, capped below by zero. For any `T`,
put `A` equal to the regions in its neighborhood. Then `T` is contained in
the records counted by `n(A)` and `|N(T)|=c|A|`; its deficiency is no larger
than `D`. Conversely a maximizing `A` gives the lower bound already proved.
Thus the maximum matching leaves exactly `D` unmatched. QED.

The matching theorem and augmenting paths are classical. Here `r=3`
reduces the mathematical obstruction to eight region subsets, but computing
their exact `n(A)` still requires the overflow classes or separately stored
counts. The compact main header alone does not contain a free census of an
arbitrarily long overflow list.

**Corollary (closure with one promotion).** Maintain a main placement of
maximum cardinality. Insert by searching a path for the incoming record;
if none exists, append it to overflow. Removing an overflow record leaves
main placement maximum. After removing one main record, search the overflow
records for a feasible augmenting path and promote one if any exists.
Exactly zero or one promotions restore maximum cardinality.

**Proof.** Adding or removing one record changes the matching optimum by at
most one. On insertion, any larger matching than the old optimum must have
an augmenting component containing the new record; the complete local
search finds it. On main deletion, an improvement over the surviving main
matching is an augmenting path from an unmatched overflow record to the
new vacancy (possibly through resident owners). Finding any such path adds
one, which already reaches the old optimum upper bound; if none exists,
the surviving matching is maximum. Removing an unmatched record cannot
invalidate the existing maximum matching. QED.

This gives a bounded **number of owner relocations** per successful local
promotion. It does not give bounded overflow discovery work. With no
separate eligibility index, deletion can inspect every overflow node, and
exact-key lookup can also traverse every node. The head pointer does not
eliminate those dependent reads.

## 5. Global capacity and dynamic-family counterexamples

**Restricted-neighborhood saturation.** At `r=3,c=8`, 17 distinct keys all
eligible for `{0,1}` require at least one overflow record, although the
third region has eight empty slots. Growth that leaves their eligibility
sets unchanged does not remove this obstruction. Exact full-hash collisions
can produce arbitrarily many such keys; correctness must retain all of
them and charge their spill path.

**A current witness need not support a future split.** Suppose two hidden
hashes share the same current projected tag and eligibility but differ in
the next bit used by a capacity split. The current compact images can be
identical while the mandatory successor regions differ. A controller using
only that image cannot perform both splits correctly. Reading a cached full
hash from each stable node is a valid solution; the node access is real
work and is additional to moving a Box handle.

More generally, fix one current location and permit `d` future binary
refinements, with all `2^d` route strings realizable while every other
accessible field is held fixed. Any self-contained per-record projection
that determines all those future routes must distinguish at least `2^d`
classes, and therefore carry at least `d` bits. If physical placement,
relative order or owner addresses encode route information, they are part
of the accessible representation and count toward its distinguishable
states. The statement does not ignore the implicit information studied in
#26 and does not claim a per-record bound for arbitrary joint encodings.

This future-distinguishability argument identifies the closure boundary:
the common refinement of the current query and move predicates need not
be closed under future growth/reseeding transformations. A bounded current
projection can deliberately pay refinement reads on growth, or retain
sufficient route information from the outset. No fixed tag makes both
choices free.

## 6. Projection bits have a shared physical budget

Mask bits can distinguish query candidates as well as movement classes.
That sharing does not create extra information capacity. Consider profile
`e` with `n_e` main records, query probability `q_e`, and `M_e` fingerprint
codes reserved for that profile. Suppose fingerprints of an absent query
and resident keys are independent and uniform within their profile. Then

`E[false candidates] = sum_e q_e n_e / M_e`.

This is an expectation under the stated random model, not a guarantee for
adversarial hashes. With `L=sum_e M_e` available live projection codes,
Cauchy--Schwarz gives

`E[false candidates] >= (sum_e sqrt(q_e n_e))^2 / L`.

Equality in the continuous relaxation uses `M_e` proportional to
`sqrt(q_e n_e)`; integer code allocations may be worse. If query profiles
follow the resident distribution, `q_e=n_e/n`, this bound is `n/L`, attained
by allocating codes in proportion to resident counts. No free reduction in
false candidates follows merely from giving part of the same tag to
eligibility.

Consequently a control with universally free placement must be allowed to
use its entire 15-bit live-tag budget for the fingerprint. Holding its
eligibility bits to `111` and retaining only twelve filter bits is a useful
same-format ablation, but is not the strongest same-byte control. The
experiment should retain both. As usual, a stronger global SwissTable
control remains necessary because this local information model does not
charge its whole query/write path or global packing.

## 7. Relation to the inherited mathematical results

- **#26:** the useful family is a closed collection of physical owner
  associations, but its implicit position information now serves a fixed
  arithmetic owner correspondence. We do not reintroduce a dense global
  ordering that forces linear insertion movement.
- **#28:** the fixed-region placement system is an integral matching
  constraint system. Its elementary kernel changes are alternating paths
  and cycles; marking the incoming record selects an augmenting component.
  The bounded path proof is a concrete exact-identity lift, and the
  compact header supplies the witness predicates that the old Graver
  existence proof left to a separate maintained index. No bound is
  transferred to an unbounded number of regions or arbitrary new
  key-dependent placement rules.
- **#34:** native object addresses remain fixed, and the model counts
  compact-header reads/writes separately from owner-line reads/writes.
  Bounded moved owners does not establish lower cache traffic: all repair
  operations also update the shared compact line, which can become a
  coherence hotspot under concurrent access.
- **P compatibility:** the completed-state proof requires atomic agreement
  between each lane and its owner. A reader can otherwise see a new tag
  with an old owner, or miss a relocating key. A lock supplies one valid
  bridge. Local Seal compatibility requires a separately proved observation
  protocol, generation lifetime and native reclamation scheme; this note
  grants none by implication.

## 8. What the executable oracle establishes

`projection_oracle.rs` enumerates every admitted projected main layout for
three regions with two slots each, then every nonempty incoming eligibility
mask. It compares BFS feasibility and minimum relocation count with an
independent dynamic-programming assignment solver, verifies every emitted
path and every saturated cut, and separately checks the Hall deficiency
formula over all eligibility-count vectors with up to eight records.

These finite checks independently exercise the three-region specialization.
They do not replace the parameterized proofs, validate arbitrary-key Rust
ownership, check weak-memory publication, or measure physical CPU costs.
