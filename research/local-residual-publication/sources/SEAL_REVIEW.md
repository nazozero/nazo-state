# Local seal: independent proof and counterexamples

Issue #25, theoretical follow-up after checkpoint
`4b73c51bee0afc3814e1ccd09a294ef6521e39a4`.
Sections 1–5 review a newly proposed representation; Section 6 separately binds
the subsequent source inspection. No experiment, performance result or global
originality claim is approved merely by this review.

## 1. Exact reachable-state grammar

Use the fixed tree with unobservable balancing root 0. The public operation
replaces one prepared visible scalar at `v>0`. For a nonzero increment, install
each non-anchor edge of the path from `v` to root once with fresh generation
`g`; install the edge `v-1` last. That last real edge store is commit.

An edge word carries `(base, delta, generation, seal)`. Only the final committing
edge receives `seal=true`; all earlier installations of that generation receive
false. Do not perform postcommit cleanup, precommit abort clearing, same-generation
rewrites or arbitrary swaps in this interface. No-op replacements install
nothing. A sole writer starts a new generation only after the old operation
finished. Old committed deltas are absorbed into the base on the next installation.
Every generation is fresh and exhaustion stops before mutation.

The scalar implementation can use `base:16, delta:16, generation:31, seal:1`
within one 64-bit atomic word. The maximum allowed generation is `2^31-1`, not
`u32::MAX`: `u32::checked_add` alone is insufficient to enforce this packing.
All compared identities include the whole word. SC is the reviewed memory model.

## 2. Why an address and remote phase are unnecessary

For a coherent incident collection at a **visible** vertex, compute

```
Q   = XOR_e (base_e XOR delta_e)
G   = max_e generation_e
rho = XOR_(e : generation_e=G) delta_e
s   = OR_(e : generation_e=G) seal_e.
```

The affine term, if present, is added to `Q`. Retain `G` even when `rho=0`.
All smaller generations are committed because the serial writer could not
have installed `G` otherwise. A maximum-generation seal proves commitment of
`G`, since that word is created by the final committing store itself.

The decisive converse is:

> If `rho != 0` and no maximum-generation seal is incident, `G` is pending.

Assume otherwise, that `G` committed. If this visible vertex was its target,
the final anchor edge was incident and carried the seal. Since the local
maximum is still `G`, that edge cannot have been overwritten by a later
generation; cleanup and same-generation rewrites are excluded. Thus its seal
would still be observed, contradicting the premise.

Otherwise, a visible vertex touched by that committed target-to-root path is
internal. At commit its two incident path edges both carried generation `G`
and equal deltas. Neither could since have been overwritten without producing
a larger local generation. Both remain, so their coefficient is zero, again a
contradiction. The only other endpoint is the hidden root, expressly excluded
from the query domain.

Consequently the local decoder is simply

```
answer = Q XOR (if s { 0 } else { rho }).
```

It needs no anchor address, global publication word, descriptor or remote phase
read. A zero coefficient makes the phase irrelevant. A nonzero coefficient uses
the locally distinguishable sealed/necessarily-pending cases above.

The generation is both interpretation evidence and a nonrepeating identity.
Whole-word double collection gives a common frozen incident interval. The
coherent-state lemma is valid throughout that interval, so an accepted read
linearizes there. Mixed first collections can compute an invalid tentative
answer, but validation must reject them before return. Double collection itself
is an inherited technique, not the claimed mathematical contribution.

## 3. The general condition behind the tree example

For a fixed binary linear decoder `x=a+A c`, consider a prepared nonzero increment
`q` installed once per cell in `H=supp(q)`, with final committing cell `a* in H`.
Let `O` be the fixed observable row domain. A sufficient condition for the same
local-seal rule is

```
supp(Aq) intersect O subseteq N({a*}),
```

where `N({a*})` is the set of rows that actually observe the committing cell.
Keep all the freshness, serialization and no-cleanup assumptions from Section 1.

If a coherent row's maximum generation committed without a local seal, its
committing cell is absent from that row. Its complete residual must therefore
be zero by the coverage condition. All its generation-`G` installed terms still
remain when the local maximum is `G`, so its coefficient is zero. This proves
the same converse without requiring uniform deltas or tree geometry.

The single visible replacement with a balancing root is a useful special case:
the observable residual contains only `v`, and the committing edge observes it.
The potential contribution is this relationship between **observable residual
coverage and local phase inference**. It is not a claim to have invented direct
sums, incidence decoding, seals, version tags or optimistic validation. The
current implementation effort should expose only the already proved replacement
interface; this sufficient theorem does not certify arbitrary prepared batches.

## 4. Exact negative controls and their scope

### Dropping the seal loses necessary information in this representation

Use the five-vertex arithmetic tree, all visible values initially zero. Vertex 1
observes its parent edge 0 and child edge 3 leading to vertex 4.

- History A replaces vertex 4 by 1 and pauses after installing non-anchor edge
  0. That word is `(0,1,1,false)` and edge 3 remains initial. Vertex 1 is still 0.
- History B starts from the same state and replaces vertex 1 by 1. Its sole edge
  0 commits as `(0,1,1,true)`; edge 3 remains initial. Vertex 1 is now 1.

After erasing the seal, every incident `(base,delta,generation)` word at vertex
1 is identical in these two histories, but the required answers differ. An exact
decoder restricted to that local transcript cannot distinguish them. This is
an information-separation witness for the stated fields and state grammar.
It is **not** an unrestricted theorem that every publication algorithm needs
one extra bit: another representation, schedule, access or observer contract
may expose the distinguishing information differently.

### Querying the hidden root is incorrect even with one writer

Complete the replacement of vertex 4 by 1 from the all-zero state. Root 0 sees
edge 0 with `(base=0,delta=1,g=1,seal=false)`; its other edges remain initial.
The local-seal decoder returns `Q XOR rho = 0`, although the true balancing
coordinate is 1. The earlier address-bearing anchor reader could decode the
root; that property is deliberately lost here. A dedicated visible-position
API or equivalent admission check must prohibit this query.

### General swaps and cleanup cannot silently enter this type

A nonadjacent swap can commit a nonzero residual at one visible endpoint whose
incident edges contain no seal. For example, swapping visible vertices 1 and 2
through root 0 and sealing only the edge incident to 2 leaves vertex 1 with a
committed nonzero unsealed coefficient. The new decoder misclassifies it as
pending. Cleanup or abort also invalidates the proof that the complete current
generation's local support still remains. Such operations require a new proof
and representation, not reuse of this method by convention.

## 5. Costs, planes and remaining obligations

The dedicated replacement representation uses `N` packed words for `N` visible
scalars plus a hidden root. It has no shared control word or per-operation
allocation. A nonzero depth-`L` replacement uses `L` data-edge stores, including
commit, and one old-word load per install. The parent-chain route is constant
scratch; operand reads and initialization are charged separately. A successful
visible point attempt has at most six incident atomic loads and no additional
phase or anchor load. Failed attempts remain part of total cost. Generation
capacity, full-word validation, writer failure and retained native data remain
real constraints.

In writer-owned planes, apply the lemma within each serial plane. With fixed
owner-domain initialization, point readers can select only the owner's plane;
see [PLANE_REVIEW.md](PLANE_REVIEW.md). Removing anchor addresses also removes
their remote slot lookup, but does not remove locating the incident owner slots
in a sparse layout. A joint visible query can validate its whole union of words
and evaluate the same local functions at their common interval. This supplies
no cross-writer atomic mutation or state-dependent conflicting replacement
admission theorem.

Finite model and Rust results must be reported separately when actually run.
These mathematical conclusions do not approve uninspected code, memory-order
weakening or engine behavior. The following source review has its own evidence
boundary.

## 6. Subsequent independent source inspection

The replacement-only source and its evidence generator were read in full, with
these reviewed SHA-256 values:

| File | SHA-256 |
|---|---|
| `prototype/src/seal.rs` | `70201b655c278f30e9299461708bb2dc2a71a96efbc278d39ffe707cb623f1da` |
| `prototype/src/bin/seal_evidence.rs` | `6d54292d08439a7d4abd77299e85728c5fe25f9ad6efe385f7f3317764f3053f` |

No source defect was found under the stated finite SC replacement contract.
The module has its own `Writer`, `Reader` and `Repair` types; it exposes no swap,
cleanup or abort method that could silently enter the wrong state grammar.
Public index `i` maps to encoded vertex `i+1`, and the incident-row helper checks
`i < visible_count`. The root has no logical read API. `inspect_paused` exposes
only raw diagnostic words with an explicit stopped-writer interpretation
precondition. An empty constructor is allowed, but no index can be read or
replaced in that empty visible domain.

The constructor computes the subtree sums of the visible values directly; the
balancing root is implicit and has no separately allocated scalar. Fresh
generations are capped at `0x7fff_ffff` before nonzero mutation. Packing is private,
generation is writer-private, unpacking masks the seal bit, and the reachable
writer transitions preserve the cap. The actual `MAX-1 -> MAX` installation in
the test source exercises the field boundary, rather than merely setting an
already exhausted counter and observing rejection. No-op replacement consumes
neither a generation nor a store, including at exhaustion.

The writer starts at `parent(i+1)`, installs each ancestor edge unsealed, then
installs target edge `i` sealed and finishes. No edge is installed twice in one
generation. Absorption of an old delta is justified by the sole writer's
completed-operation invariant. A dropped partial repair finishes without new
allocation; forgetting it leaves the writer pending and prevents generation
reuse. These are the same scoped safety/progress boundaries as the earlier
prototype, not a crash-recovery or abort guarantee.

The reader summary retains the maximum on cancellation, ORs seals only at that
maximum and uses the proved local formula. There is no phase, anchor or hint
load path. Both collections compare the complete packed words, including all
31 generation bits and the seal. Failed-attempt raw and validation loads are
retained in its counters. Pure public `Word`/`Summary` helpers do not provide an
API for injecting malformed words into the shared representation.

Six focused tests were inspected: every exposed store over three rounds of
eight visible targets and replacement values 0 through 9; a reader paused across
nine completed replacements; deliberately clearing a committed seal as a
negative control; the finite generation boundary and no-op at exhaustion;
forgetting a partial repair; and normal drop completion. Inspection of those
tests is not a claim that they were executed by this reviewer, nor exhaustive
coverage of all scalar values or schedules.

The harness contains 64 deterministic scheduled histories and 16 threaded
history cases, each against visible scalar replacement semantics. Read/write
records use the same public indices without an additional encoded-coordinate
shift. Read traces distinguish total raw loads, validation loads, phase loads,
anchor loads and retries. Its atomic event clock is explicitly instrumentation.
Cost cases use the same deterministic seed 731 and logical replacement inputs
as the address-bearing replacement harness, while labeling counts rather than
timings. They separately report commit stores already included in data stores,
operand/update loads, atomic payload bytes and private Rust type sizes.

Compilation, actual history acceptance and comparative receipts are subsequent
gates. No test or compiler command was rerun for this source inspection.
