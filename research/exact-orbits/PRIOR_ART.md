# Provenance and novelty boundary

Issue #26, checked 2026-11-29. This is a bounded primary-source comparison,
not a worldwide priority clearance. The source texts below were inspected
again during this task; the frozen #16 source audit supplies broader background
and its explicitly limited reading coverage.

## Primary sources inspected

| Source | Inspected material | Relevance and difference |
|---|---|---|
| Franceschini and Grossi, *Optimal Implicit Dictionaries over Unbounded Universes*, author manuscript 2005, journal 2006. <https://pages.di.unipi.it/grossi/PAPERS/jfit.pdf> | Introduction/model and section 2.1 | Key ordering encodes metadata; pairs encode bits. Search and amortized update bounds belong to their fully visible distinct-key model. Our residues omit one identity bit and may repeat, and the claim concerns exact native survivor relocation under all insert/delete requests. Neither permutation encoding nor implicit dictionaries are invented here. |
| Jiang, Mateescu, Schwartz and Bruck, *Rank Modulation for Flash Memories*, IEEE TIT 55(6), 2009. <https://www.paradise.caltech.edu/~mateescu/papers/rank_modulation_journal09.pdf> | Introduction and section IV, especially Definition 12 | Used-state subsets, multiple representations, interpretation maps and update maps are established. Their push-to-top metric and fixed flash cells differ from canonical vacancies, changing membership and immutable native payload identities. |
| En Gad, Jiang and Bruck, *Compressed Encoding for Rank Modulation*, ISIT 2011. <https://people.engr.tamu.edu/ajiang/ISIT2011_Compressed.pdf> | Model/introduction and bounded-rewrite construction discussion | Coset/permutation constructions and reachable-neighborhood counting have prior precedent. The allowed operations, cost metric and logical requests differ from this task. |
| Franceschini and Munro, *Implicit Dictionaries with O(1) Modifications per Update and Fast Search*, SODA 2006. <https://iris.uniroma1.it/handle/11573/58689> | Institutional author abstract only; full proof not read here | It separates exchange count from total work and disproves a proposed general penalty from constant exchanges in its fully visible comparison-key model. We import no exact search-time exponent or construction. The present linear global search is not justified as a universal lower bound. |
| Alur, Henzinger, Kupferman and Vardi, *Alternating Refinement Relations*, CONCUR 1998. <https://www.cs.huji.ac.il/~ornak/publications/concur98.pdf> | Abstract and introduction | Adversarial requests versus implementation choices and fixed-point verification are established foundations. The issue-specific contribution is the exact physical-state semantics and complete certificates, not invention of safety-game elimination. |

No original theorem from these papers is used as an unproved substitute for
the new exact-state certificates. Their complete proof developments were not
reimplemented or formalized. No timing result is imported.

## Frozen project antecedents

- #3, `5fc11dd75f7d51daad150d85bee7c238cb87e671`: K4 endpoint construction,
  empty-star-center invariant, last-hole obstruction, no-movement homogeneous
  partition argument and the known packed-prefix/suffix selector upper bound.
- #16, `01e9e2854fe21bc0289307db580907ab8b51921b`: S4/V4 full/face subsystem,
  exact finite synthesis, rank-normalization bridge and qualified rank-equivariant
  d=1 impossibility. The new arbitrary-universe positive uses that bridge.
- #21, `e4743a0748e783bebbd7746edddb78c878ee7ef4`: safety-game interface,
  static-versus-dynamic counterexample and scoped scientific acceptance gates.

Finite safety elimination, SAT search, symmetry reduction and Cartesian
products are established tools. Recovering the K4 invariant is an independent
verification result, not a new K4 theorem.

## Actual additions in this branch

1. A fully closed, exact four-slot rank family with zero mutable origin bits
   and at most two survivor transfers into vacancies; all lower occupancy and
   repeated-residue requests are included. The fixed 79-state witness plus
   inherited bridge gives a parameterized construction over ordered universes.
2. A fully charged one-bit selector model on four residues, with a complete
   winning kernel; an adjacent same-resource decoder pair has static coverage
   but an empty safety kernel and a four-request failure bound from empty.
3. The exact record-local binary selector/capacity tradeoff, including matching
   one-movement upper bound, and its multi-home composition-cover reduction.
4. Explicit block-product lifting of the complete local family, preserving
   full capacity and movement bounds while charging global linear discovery.
5. Exact deletion-face/cycle characterization, the four-slot universal
   two-transfer bridge, its parameterized fixed-label support barrier, and
   complete fiber/cubic-basis analysis of the accepted table. These use
   established permutation and Boolean methods in the declared update model.
6. A proof-only dense ordered product derives routing boundaries from decoded
   records, composes two local controllers in at most five direct transfers,
   and proves a matching asymptotic crossing obstruction for that invariant.
   Binary search and sorted-block cascades themselves are established ideas;
   they are not presented as newly invented techniques.

These are concrete new-to-project constructions and deductions with inspectable
proofs. The algorithmic template, coding language and proof techniques are
not claimed to originate here. A further literature review is needed before
making a scholarly first-in-the-world claim for the exact tradeoffs or families.

The current implemented product's bottleneck is key discovery and decoding cost.
The proved ordered alternative improves discovery but pays linear movement;
combining fast discovery with low movement remains open here. Eliminating
one origin bit per entry does not by itself remove the cached hash, generic K,
occupancy representation or allocator padding of Nazo-State. This branch makes
no production-engine speed, byte-saving, concurrency or durability claim.
