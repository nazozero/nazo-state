# Second round: zero origin state with one permitted relocation

Tracker: https://github.com/nazozero/nazo-state/issues/8

This is a separate theoretical follow-up to the frozen first experimental round. No benchmark source, script, measurement input or production code was changed for this note. The general case `b=0,d=1` for a full four-slot or eight-slot region remains **unsettled**. The negative results below reject particular models/candidates; they do not claim a general impossibility or literature novelty.

## Model carried forward

Use the strict region model of `ORIGIN_MOVEMENT.md`, except an update may relocate at most one existing record. Every live key `(home,q)` occupies its own record containing unchanged residue and opaque native payload. Empty slots are canonical. There is no persistent auxiliary state or residue rewriting. A query may inspect the full region, but cannot mutate it or interpret payload bytes as metadata. The payload of an existing logical key must retain its association with that key after every operation.

An insertion may place its new record freely; the movement budget counts existing records. A deletion may erase the selected record freely and relocate at most one survivor. An exchange of two existing records counts as two relocations, even if an implementation uses a temporary register. A move into a hole is one relocation. The state between operations, rather than intermediate stores within one sequential operation, is the exact representation considered here.

Both `(0,q)` and `(1,q)` can coexist, potentially with different opaque payloads. A decoder cannot silently exchange their values by reinterpreting two unchanged slots. That would be an incorrect update, even though the key set and residue multiset stay unchanged.

## Why the previous proof stops at d=0

The singleton argument no longer forces a record's current slot into a fixed singleton-allowed set. When other records are removed, the survivor may move during any one of those deletions. Consequently, its eventual singleton slot can depend on the deletion path. Applying the no-movement pigeonhole proof unchanged would be invalid.

A failed construction does not repair this gap. Conversely, observing that there are enough permutations to store the bits does not establish a valid update algorithm.

## Static counting: m=4 is the first plausible full region

Fix `n` distinct residues and identical opaque payload values. Each of the `2^n` home assignments gives a different exact dictionary. The visible physical arrangements number at most

`P(m,n) = m!/(m-n)!`,

because the residues are distinct and unused slots have one canonical state. A necessary static condition is therefore `P(m,n) >= 2^n`.

At full occupancy this becomes `m! >= 2^m`. Two-slot and three-slot regions fail before movement costs are considered. Four slots pass with 24 permutations for 16 home assignments; eight slots pass with 40,320 permutations for 256 home assignments. Passing this count says only that a static injection is not ruled out. It does not construct one, preserve opaque payload associations through updates, or cover repeated residues.

At less than full occupancy, empty positions provide additional positional choices. At full occupancy there is no empty-slot information left. A prospective decoder must therefore specify its full-region encoding explicitly, rather than rely on a middle gap or a free-slot marker that disappears when the last insertion succeeds.

## Rejected candidate: leave-one-out permutation parity

A tempting metadata-free decoder is to sort the distinct residues conceptually, view their physical order as a permutation, and use the parity of the permutation after removing a queried residue as its home bit. This requires no auxiliary stored bit; all decoding work may be done by scanning/comparing residues. It nevertheless cannot represent all origin assignments.

For even `m=2g`, label residues by sorted rank `i`, let `p_i` be the position of rank `i`, and let `epsilon` be the full permutation's inversion parity. Removing rank `i` removes a number of inversions congruent to `p_i+i` modulo 2. The proposed decoded home is

`h_i = epsilon XOR ((p_i+i) mod 2)`.

Let `H_even` count home-one keys among even ranks and `H_odd` count home-one keys among odd ranks. Exactly `g` physical positions are odd. If `epsilon=0`, the formula would imply `g+H_even-H_odd` odd positions; if `epsilon=1`, it implies `g-H_even+H_odd`. Either way, correctness requires

`H_even = H_odd`.

Thus this decoder can represent at most

`sum_k C(g,k)^2 = C(2g,g)`

home assignments: only 6 of 16 for four slots, or 70 of 256 for eight slots. A concrete unsupported assignment gives home one only to the smallest residue and home zero to every other residue. This is a valid exact dictionary with all residues distinct, so it already disproves the candidate. No insertion/deletion experiment is needed to reject it.

The result is about this parity decoder, not all permutation codes. A richer permutation classifier may use more information than parity and positional parity. The general static counting test leaves room for such a code at `m=4` and `m=8`.

The candidate also leaves tie handling unspecified for equal residues from opposite homes. Its failure on distinct residues makes that omission irrelevant to rejection, but any future positive result must handle those ties and their payload associations explicitly.

## Exact finite constraint problem for the next discriminator

The next useful computation was formulated as a finite synthesis/refutation problem, not a timing benchmark. The frozen formulation follows; executed outcomes are now in `theory/RESULTS.md`.

### State variables

Choose a finite residue alphabet `Q={0,...,u-1}` and fixed slot count `m`. A visible state `s` is an array in `(Q union {empty})^m`. Exclude states with more than two occurrences of a residue, since only two homes exist. Store no origin or payload marker in this visible array.

Introduce a Boolean `R_s` indicating that a visible state belongs to the algorithm's closed valid-state set. For each occupied slot introduce an unknown decoder bit `H_{s,i}`. These bits are solver variables describing a fixed read-only decoding function; they are **not stored runtime metadata**. Identical visible arrays in different histories must use the same decoder bits.

For each valid state, equal residues in two slots must receive opposite decoder homes. A residue occurring once may receive either home. The empty state must be valid. The decoder thereby defines the exact key at each occupied slot and which slot supplies that key's opaque value.

### Legal physical transitions

For an insertion of absent `(h,q)` with a free slot, enumerate:

1. Insert directly into any free slot.
2. Move one existing record from occupied slot `a` into any free slot `b`, then insert the new record into any slot empty after that move. The new slot may be `a`, but need not be when more than one free slot existed.

For deletion of present `(h,q)`, select its decoder-identified slot, erase it, then either stop or move one other occupied record into any now-empty slot. Including pre-existing holes matters; limiting the move to the just-deleted hole would accidentally rule out permitted algorithms.

Every transition must preserve each surviving record's identity: the decoder bit at its destination must equal its previous decoder bit. The new record must decode to its requested home. This condition is essential even when two records have equal residues. Tracking only the new key set would falsely allow a transition to swap their opaque payload ownership without moving the corresponding records.

No payload bytes need to appear in the solver. The identity-preservation constraint is a symbolic condition that makes the transition correct for arbitrary opaque values, including equal values and unequal values.

### Closure constraints

For each `R_s=true` and each legal requested operation, require at least one enumerated successor `t` satisfying `R_t=true` and all identity constraints. An absent deletion can be a no-op. Replacing an existing key's value does not need to change its residue or decoder state. Exact read-only queries simply use the decoder; every absent home/residue combination must be reported absent.

All operations from the empty state then remain inside the closed set, and arbitrary insertion sequences force representations of every logical map with at most `m` live keys. A finite closed set plus explicit successor choices would be a constructive witness for that alphabet. An unsatisfiable instance would be a finite obstruction under the stated model.

### Scope and next run

Start with `m=4,u=3`, then `u=4`. There are at most 256 and 625 visible arrays respectively before filtering duplicate multiplicities. These are state-count ceilings, not claims about solver time. Retain exact constraints, an independent witness checker, and an independently checkable UNSAT proof if supported by the solver.

An UNSAT result for a finite alphabet rules out any algorithm satisfying this same model over a larger alphabet: restrict that larger algorithm to operations using the finite subset. A SAT result establishes only the finite-alphabet construction. It does not justify assuming that arbitrary numeric residues behave only through their relative order, nor that the witness extends to an unbounded universe.

Do not impose one canonical representation per logical map: that would prohibit valid history-dependent physical layouts even though they retain no hidden state. Do not use state-dependent renaming of slots as a symmetry reduction unless its preservation of physical movement costs and decoder consistency is proved. Global fixed renaming is a different matter.

For any positive finite result, the next proof obligations are extension to larger residue alphabets, a compact computable decoder, exact successful and unsuccessful queries, bounded moves for every transition, opaque-value preservation, and a complete charge for every persistent bit. Only then would it make sense to build and time a native Rust implementation.

## Literature triage: why this is not automatically a new question

[Franceschini and Munro, SODA 2006, *Implicit Dictionaries with O(1) Modifications per Update and Fast Search*](https://iris.uniroma1.it/handle/11573/58689) studies permutation-based implicit dictionaries and disproves a conjectured consequence of a constant number of modifications. Its institutional abstract permits a constant number of logarithmic-bit auxiliary integers. It is therefore an essential prior-art lead, but does not by itself establish our exact zero-state/one-relocation result. The constant in `O(1)` is not necessarily one.

[Truelsen's 2015 thesis, Chapter 3](https://cs.au.dk/~gerth/advising/thesis/jakob-truelsen.pdf) distinguishes weak implicit structures with constant auxiliary words from strict structures retaining only the size. This distinction reinforces why every retained boundary, counter or decoder seed must be charged. Standard implicit dictionaries also normally retain full keys; omitting an independent origin bit is an additional representation issue here.

[Li, Liang, Yu and Zhou, FOCS 2023, *Tight Cell-Probe Lower Bounds for Dynamic Succinct Dictionaries*](https://arxiv.org/abs/2306.02253v3) proves space/operation-time tradeoffs and, for a key-value setting, an expected update-time lower bound independent of query time. Cell probes and native-record relocations are different measures. Its asymptotic statement cannot be substituted for a proof about exactly one relocation in a fixed four-slot region.

These sources identify relevant established areas and model differences. They are not a completed literature novelty audit and do not authorize calling the proposed frontier new. The only new work claimed in this note is the local derivation, rejection and explicit formulation performed for this research program.
