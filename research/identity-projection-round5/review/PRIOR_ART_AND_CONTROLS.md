# Independent prior-art and control review

Reviewed 2026-11-29 for Issue #34, against inherited checkpoint
`1778a60935b851e463d02cc05b3a7b50d20b8fd3`. This review belongs to the
round-five research branch. It does not alter the parent evidence, claim an
external peer review, or certify worldwide originality.

## 1. What the proposed four-line family must distinguish

The initial proposal is a 64-byte certificate header and three 64-byte owner
regions, each containing eight one-word native owning handles. Twenty-four
16-bit descriptors record occupancy, a three-bit region-eligibility class,
and a twelve-bit query fingerprint. The same header should expose query
candidates, vacancies, and the residual graph used to discover a legal local
move. Exact equality is checked against the complete native key.

The executable compares the entire descriptor, including its role class.
Four equally likely role classes derived from two independent hash bits also
filter queries. Thus twelve *dedicated fingerprint bits* plus the role class
provide fourteen bits of joint discrimination under the uniform-hash model.
The source's `tag_bits_remaining=12` for modes zero and one reports the
dedicated field width; it is not a claim of only twelve effective query bits.
The fifteen-bit free control gains one effective bit in this particular
implementation, while also removing placement restrictions.

This is a useful concrete mathematical object. Its scientific contribution
cannot simply be that compact metadata performs more than one job: that is
already central to several established designs.

| Primary source, opened for this review | Relevant established construction | Consequence for the new claim |
| --- | --- | --- |
| [Abseil, Swiss tables design notes](https://abseil.io/about/design/swisstables), Metadata Information/Lookup | Compact control bytes supply occupancy and fingerprints; a vector comparison produces candidates and empty controls stop probing. Exact equality resolves candidates. | A header supplying query candidates and vacancies is an existing pattern. Count its actual access and update costs. |
| [Meta, F14 design](https://engineering.fb.com/2019/04/25/developer-tools/f14/), Reference-counted tombstones | Chunk filtering and active-overflow counters support stopping after a local miss. Erasing an overflowed key adjusts the counters along its route. | The parent's crossing counters and continuation role are not a new routing algorithm. Moving the Boolean into a permutation does not eliminate counter maintenance. |
| [Fan, Andersen and Kaminsky, MemC3, NSDI 2013](https://www.cs.cmu.edu/~dga/papers/memc3-nsdi2013.pdf), Sections 3.1–3.2 | A short tag filters pointers to full variable-length key/value records and reconstructs the alternate bucket using an involution. Path discovery is separate from moving records. | Combining exact native records with one projection for filtering and relocation already has a direct predecessor. This is closer than approximate filters alone. |
| [Fan et al., Cuckoo Filter, CoNEXT 2014](https://www.cs.cmu.edu/~dga/papers/cuckoo-conext2014.pdf), Sections 3–4 | The same fingerprint selects candidate buckets and reconstructs the alternate bucket without the original key. Approximate deletion assumes the key was previously inserted. | Preserve exact collision fibres and absent-delete semantics. A filter's arbitrary matching-copy deletion is not a valid exact-map deletion rule. |
| [Herlihy, Shavit and Tzafrir, Hopscotch Hashing](https://people.csail.mit.edu/shanir/publications/disc2008_submission_98.pdf), Section 2 and the relocation procedure | A neighborhood bitmap identifies lookup locations and supplies candidates for legal displacement into a vacancy. | Local searchable placement constraints and a bitmap move finder are not new in themselves. A local bound must include the full discovery path. |
| [Bender et al., Iceberg Hashing, v3](https://arxiv.org/html/2109.04548v3), Sections 3–4 | Stable front-yard bins use a fingerprint routing table, vacancy bitmap, fill count and floating count, with a backyard and a resizing construction. | Stability, low associativity, small routing metadata and a charged exceptional path are established joint objectives. Our fixed-width hardware model is different from its asymptotic word/EM assumptions. |
| [Eppstein, Cuckoo Filter: Simplification and Analysis, SWAT 2016](https://arxiv.org/pdf/1604.06067), Sections 1–2 | A simplified fingerprint-based alternate-location rule admits a high-probability analysis under explicit fingerprint-size and block-size conditions. | A short projection can impose a real capacity/failure tradeoff; finite local closure is not a probabilistic global load-factor proof. |
| [Bender et al., Don't Thrash: How to Cache Your Hash on Flash, PVLDB 2012](https://arxiv.org/pdf/1208.0290), Section 3, Resizing | Quotient filters expand without rehashing keys by transferring a remainder bit into the quotient. | Consuming stored fingerprint bits to reveal future split destinations is established; the exact-node physical-cost experiment is the contribution tested here. |
| [Dayan et al., InfiniFilter, SIGMOD 2023](https://users.cs.utah.edu/~pandey/courses/cs6968/spring23/papers/infinifilter.pdf), indexed primary-manuscript introduction; [author's artifact](https://github.com/nivdayan/FilterLibrary) | Variable fingerprint lengths and unary ages moderate the cost of fingerprint sacrifice. The paper also describes rejuvenating old fingerprints when an original key is observed. | Neither window consumption nor query-time fingerprint refresh should be presented as a new principle. Full manuscript extraction was unavailable in this review; this entry is limited to the retrieved primary excerpt and author artifact description. |

Only primary technical sources are used here. The historical performance
numbers in those papers are not current measurements on this host and are not
our comparison results. The parent's implicit-dictionary and Graver citations
remain in `../cache-line-orbits/theory/PRIOR_ART.md` and its frozen inputs.

## 2. An important control can remove the reason to move

Suppose a header query already identifies each matching owner slot, all owner
handles have the same width, and there is no other requirement on which of
the three owner regions may hold a key. Then the family permitting every live
identity in any vacant slot strictly contains every family with restricted
eligibility. A non-full tile can insert into a vacancy without moving a
survivor. Restricting eligibility can introduce a Hall obstruction even while
other regions have unused slots.

This observation is independent of a particular hashing scheme. It does not
disprove the restricted family's bounded-move theorem. It asks whether the
restriction pays for itself in the actual workload. There must be a necessary
benefit, such as fewer queried owner regions, a useful publication constraint,
or an invariant needed by a future capacity transition. Synthetic placement
restrictions followed by an efficient repair algorithm are not by themselves
an improvement to a general map.

The unrestricted control must also spend the saved representation budget:
with sixteen bits per descriptor, it can use one occupancy bit and **fifteen
filter bits**. A causal control that keeps only twelve filter bits is useful,
but is not the strongest use of the same space. Record both purposes clearly:

| Variant | Purpose |
| --- | --- |
| Restricted roles, header-derived move graph | Proposed shared query/update representation |
| Same roles and placements, obtain move eligibility from `Node.hash` | Isolate the cost eliminated by the maintained projection |
| Free placement, same twelve filter bits | Isolate eligibility constraints while keeping this query predicate fixed |
| Free placement, fifteen filter bits | Strong use of the identical descriptor-byte budget |
| `hashbrown::HashTable<Box<Node<K,V>>>` | Mature optimized complete-map control with identical native ownership |

The unrestricted variant need not imitate a restricted controller's repairs.
An improvement over the node-derived-role ablation is a local projection
benefit; an improvement over the optimized free family is a different and
stronger claim.

The first executable campaign uses the optimized fifteen-bit free family and
its retained-window counterpart, not the optional twelve-bit free causal
control. The table above lists the reasoning roles; it is not an assertion
that every listed control was measured.

## 3. Query sufficiency and transition sufficiency are different obligations

Let `pi(rho)` be a projection of a physical state. A negative-query procedure
is sound if every real location of the requested key is in the candidate set
computed from that projection. It may conservatively inspect extra candidates.
In contrast, a move selected solely from the projection must be legal for
**every** physical state compatible with what the mover has observed, unless
it performs and charges additional validation.

Thus discarded information is harmless to a query when it merely enlarges
the union of possible candidates, but harmless to an unconditional move only
when a useful action survives the intersection of compatible legal-action
sets. This is an elementary information-sufficiency criterion, not a claim
of a new general theorem. It gives a concrete review test:

1. State the equivalence relation induced by the stored tag.
2. Show that a tag match never excludes the exact key.
3. Show that any chosen move preserves the full key/owner association and is
   allowed for every member of its tag class.
4. List the future resize/split predicates that are not functions of the tag.
5. Charge the native-node reads, retained bits, or refinement work needed to
   answer those predicates.

The three-region residual graph can have a simple augmenting path with at
most two retained-owner moves. This is an endpoint result. Constructing its
edges can still scan all twenty-four tags; executing the plan writes tags and
owner handles; exact collision handling may read native keys; an exceptional
path or resize may cost much more. A Hall cut certifies infeasibility in the
declared local family, not a global inability to store the key.

If more distinct keys have an identical routing/projection signature than
the capacity of all their permitted regions, no rearrangement in that family
can store them. A correct arbitrary-key map therefore needs an exceptional
path, a changed representation, or a stated insertion-failure contract. Full
hash collisions must not be dismissed as statistically unlikely in the
correctness model.

## 4. A strong native-node SwissTable control is available locally

The inherited standalone crate pins `hashbrown = 0.17.2` with
`default-features = false` and `inline-more`; this exact source is available
in the Cargo cache. Its public `HashTable` API accepts externally supplied
hashes and equality callbacks. A node can carry exactly the candidate's
cached full hash, full key, and non-Clone native value:

```rust
struct Node<K, V> { hash: u64, key: K, value: V }
// Storage: hashbrown::HashTable<Box<Node<K, V>>>
// Lookup: table.find(hash, |n| n.hash == hash && n.key == key)
// Entry: table.entry(hash, exact_eq, |n| n.hash)
// Reserve: table.reserve(additional, |n| n.hash)
```

The actual benchmark should use the real API rather than this illustrative
snippet. `hashbrown::hash_table::Entry::Occupied` supplies `get_mut()` for
in-place `mem::replace` of the value. Vacant entries allocate a node only on
successful new insertion. `find_entry(hash, exact_eq)` returns an occupied
entry whose `remove()` returns the node plus the reusable vacant entry.
`allocation_size()` exposes table allocation bytes.

This avoids comparing a candidate with cached full hashes against a baseline
that rehashes every long key during growth, or against one that reallocates a
Box on replacement. It also gives both maps one stable whole-node address
and the same exact equality contract. The complete node includes any fallback
links; if only the candidate requires those links, report the resulting byte
difference rather than hiding it.

Use the same hasher, keys, queries and native value shape. If the only timing
uses `DefaultHasher`, a follow-up with an explicitly declared cheap integer
mixer can distinguish hashing overhead from data-structure overhead. Neither
experiment makes that experimental mixer a production collision-resistance
recommendation.

## 5. Correctness and measurement discriminators

Run the smallest matrix that resolves the proposed physical saving; broad
repetition is unnecessary until the candidate clears these discriminators.

| Obligation | Concrete discriminator | Interpretation |
| --- | --- | --- |
| Exact identity | Complete hash collisions, duplicate insert, absent delete, matching tags with unequal full keys | A fingerprint is never accepted as identity |
| Native ownership | Non-Clone values, recorded addresses of survivors, exact destructor counts | Owner-handle movement is distinct from moving values |
| Bounded local construction | All small admissible states; independent augmenting/matching oracle; failed-cut check | A successful witness and a failure certificate both need verification |
| Negative-query working set | Independent shuffled misses; tiny and larger-than-cache tables | Smaller payload traffic must be attributed to the accessed representation |
| Dependency chain | A full-set value-dependent hit cycle; separately declared serial negative loop | Dependency latency is distinct from independent-query throughput |
| Sustained history | Delete/reinsert many rounds at fixed live count, plus fresh rebuild of the identical endpoint set | Detect overflow/history accumulation and inherited full-positive-cycle failures |
| Capacity changes | Tiny initial capacity, growth through several sizes, shrink and regrow | Include allocation, cached-hash/node reads, temporary memory and fallback work |
| Arbitrary keys | Borrowed byte keys with long common prefixes and equal tags; lengths varied | Include hash/equality bytes and allocation, not just integer routing |
| Physical restriction | Restricted roles versus unrestricted same-budget tags | Determine whether the restriction eliminates or creates complete-path work |

A dependent negative loop needs an explicit dependency: its next query state
must depend on the returned presence bit. Calling independent misses in a loop
does not make them dependent. The loop's state-generation and opacity costs
are part of that microbenchmark and should have an empty-control calibration;
it is not identical to a native-value pointer chase.

Record actual capacity and allocated bytes, not only requested live count.
Count overflow traversal and repair discovery, not only successfully moved
owners. Keep instrumented structural counters separate from uninstrumented
timing when counter overhead differs between implementations. Compile all
variants with the same Rust **1.100.0**, Edition **2024**, target features and
optimization settings. Preserve each completed raw round and balanced
implementation order with exact source and binary hashes.

For tag equality, some classic SWAR zero-byte tests produce additional
candidate bits because of inter-byte borrow. Extra candidates are safe only
when later checks validate them; they cannot blindly become a vacancy or
ownership witness. Tests should include adjacent zero/one byte patterns if
such a test is used.

The present inherited host evidence does not establish physical exclusivity
or usable PMU counts. New wall-time measurements can reject a cost hypothesis
and guide the next representation; they must not be relabeled as measured
coherence traffic, cache misses, retired instructions, or production service
P99/P99.9. A batch-time quantile is a batch-time quantile.

## 6. Review conclusion before results

The most defensible next result is a precise projection/refinement theorem
and an executable closed local family that removes specific native-key reads
from move discovery, with the complete-map costs exposed. The experiment may
show that free placement renders those moves unnecessary. Preserve that
outcome if it occurs: it identifies which structural restriction a future
theory must justify. It is neither a proof that original representations are
futile nor evidence that the current family has crossed a general performance
boundary.

## 7. Capacity transformation and filtering consume the same information

The second proposed experiment stores a fifteen-bit hash window starting
immediately above the initial tile-address bits. Suppose the initial address
uses `q0` bits and `d <= 15` subsequent doublings use another `d` bits. The
bottom `d` bits of that stored window now repeat information already fixed by
the current tile address. They no longer discriminate queries within that
tile. Under independent uniform hash bits, only `15-d` conditional filter
bits remain. This does not change the final map's exactness because full key
equality still resolves every candidate.

This is the same information tradeoff underlying quotient-filter resizing,
specialized here to externally owned exact records. Its local benefit is
avoiding a native-node read for an already represented split bit. Its debt
is more candidate dereferences as the window is consumed. At exhaustion,
refreshing the window needs additional information and must be charged. A
larger final table can look faster than a smaller one if it has just refreshed
its window; the experiment must report the actual remaining-bit count, not
assume a monotone size curve.

An eager fifteen-bit control refreshes from the same cached native hash at
each split. It pays the native dependency immediately and keeps the full
filter strength. Both use identical owner geometry. Compare initial reserved
tables and tables grown from zero separately: only the latter tests the
proposed accumulated multi-split saving and query cost. A preallocated
single-reserve trace separately isolates one large split. This experiment
can inform a general projection/refinement model without claiming that the
underlying bit-transfer rule is newly invented.

## 8. Native pointer identity makes the inherited implicit family applicable

The inherited #26 family encodes hidden labels by arranging exact ordered
identities. Replacing a full key or fingerprint with the address of its
live, nonzero-sized native Box supplies unique ordered identities even for
arbitrarily many colliding keys. The tag travels with its owning handle as
an opaque payload. Comparing live pointer addresses does not read the
native cached hash and does not reconstruct a pointer from an integer.

This is a useful project connection, with a precise placement of costs:
ordinary query uses the unchanged explicit tags and never decodes the
permutation; the first split already reads the owner words, then decodes a
future route bit from their arrangement. Mutations pay the inherited family
controller and at most two surviving transfers for a quartet update. The
implementation must count promotion from overflow separately from those
local survivor transfers. Concurrent allocation reuse is outside this
sequential identity argument and needs a lifetime protocol.

This connection does not establish worldwide novelty of implicit encoding,
pointer comparison or stored future-routing information. Its strongest
claim is an exact composition of the accepted project family with an
arbitrary-key native ownership model, followed by a complete physical-cost
experiment. The inherited implicit-dictionary literature remains relevant.

Specific primary sources reopened for this round are:

- [Franceschini and Grossi, Optimal Implicit Dictionaries over Unbounded
  Universes](https://pages.di.unipi.it/grossi/PAPERS/jfit.pdf), Section 2.1:
  pair order represents pointer/integer bits, and the surrounding structure
  supports dynamic dictionary updates. Relative-order bit storage and
  dynamically maintained permutation metadata are established techniques.
- [Franceschini and Grossi, Optimal Cache-Oblivious Implicit
  Dictionaries](https://pages.di.unipi.it/grossi/PAPERS/icalp03.pdf), Section
  2: pairwise permutation encodes integers and pointers within chunks; its
  comparison-model dictionary combines logarithmic time with logarithmic
  block-transfer bounds. Permutation coding with locality is not a new
  research objective introduced here.
- [Franceschini and Grossi, No Sorting? Better
  Searching!](https://pages.di.unipi.it/grossi/PAPERS/jfocs04.pdf), Section
  2: the authors explicitly address the fact that ordinary pair decoding
  becomes expensive for long keys and cannot assume all keys distinct.
  Their word-comparison scheme differs from using unique native addresses,
  but this is relevant prior recognition of decoding cost and identity
  constraints. Cheap decoding cannot be assumed from bit capacity alone.
- [Brodal, Kejlberg-Rasmussen and Truelsen, A Cache-Oblivious Implicit
  Dictionary with the Working Set
  Property](https://cs.au.dk/~gerth/papers/isaac10implicit.pdf), Sections
  2–3: movable dictionaries and pair-encoded memory-management information
  maintain dynamic implicit state. The paper's cache-oblivious asymptotics
  do not establish performance of this fixed 24-owner native-node tile.

None of these sources inspected here asserts this exact quartet future-bit
composition or its declared two-survivor bound. That limited search result
is not evidence of global absence or worldwide priority. The new static
factorial counting argument and mixed-radix enumeration should also be
described as elementary capacity reasoning rather than a novel coding
principle.

The indispensable same-footprint control stores the 24 next-route bits in
the existing eight-byte spare header word. It avoids the same native hash
reads and keeps free owner placement. At this one-bit level, the implicit
encoding saves no allocated cache line. Its controller cost cannot be
credited as a space win unless a different physical budget actually makes
that representation useful.

The separate static theorem `m! >= 2^(b m)` is correct for *pure injective
placement* at every occupancy: full occupancy gives necessity, and prefix
geometric means give enough arrangements at every smaller occupancy. It
does not imply an efficient online controller or two-move closure. The
general rank/unrank constructor changes up to `m-1` surviving positions;
cycles also need a temporary owner and additional handle transfers.

Nor does three bits per owner at 24 owners force another header line for
every explicit alternative. A naive per-owner field requires 72 bits, but
eight contiguous future-class groups plus eight five-bit counts use forty
header bits. Positions identify membership; counts identify boundaries.
The class-group control therefore represents the same three-bit routes
inside the existing header by spending bounded owner movement. Its planned
insertion/deletion bounds, seven/eight survivors, must be independently
verified before use as experimental evidence. This identifies a real
metadata-versus-recourse question that simple per-owner bit accounting
misses.

The follow-up primary-source review in `GROUPED_QUOTIENT_PRIOR_ART.md`
identifies the grouped organization as a member of the established
quotient/run/pocket-dictionary family. In particular, the same eight groups
have a unary occupancy header using at most 32 bits. The forty-bit counter
word's prefix multiplication is a decoder tradeoff, not a new grouping
principle. SIMD-first lazy negative rejection also has a direct predecessor
in Prefix Filter Section 5.2.2.

## 9. Independent harness review before the second source freeze

The second harness preserves the original five selectable implementations
and adds the implicit and packed first-split controls plus a lean Swiss
native node without the unused overflow link. All map operations remain
monomorphized. Existing-value replacement reuses the node; same-key equality
and cached hashes are matched. `Value` has no `Clone` implementation.

The split experiment builds `n` residents at requested capacity `n`, times
exactly one `reserve(n)`, then measures the resulting table. Sixteen sampled
native-value addresses must survive. The whole event is recorded as one
`reserve_call`; any per-resident normalization belongs in the labeled
analysis. Its single batch is not a percentile estimate. The ordinary
churn scenario remains enabled so expensive encoding maintenance is visible.

The separate query census follows exact candidate/equality paths, records
main and spill candidates independently, checks all hits and disjoint
misses, and runs in later diagnostic processes. These are candidate-object
counts, not PMU cache misses. Production lookup contains no newly added
counter writes. The runner verifies structural and query census coverage
separately and retains checksum, balanced-order and full timing-row checks.

One potential attribution error is explicitly excluded: zero-capacity growth
spends the hidden bit on its first tiny expansion. A retained-window scheme
could pay a few early cached-hash reads and choose the same later epoch.
Consequently a later grown-table improvement alone cannot be credited to
implicit coding. The preallocated large split isolates the intended saved
native dependency, while the packed control prices an elementary alternative.

The second harness passed all-target Rust 1.100.0 Clippy and accepted 432
u64 six-round smoke timing rows, 72 long-key smoke timing rows and 144
structural/query census rows. These small smoke runs validate contracts and
runner acceptance only; their durations are not retained as performance
evidence. The committed campaign manifest, exact source and raw rows must
establish any later performance claim.
