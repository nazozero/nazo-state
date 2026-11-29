# S4 extension and numeric-residue branch

Parent task: Issue #26. Parent checkpoint:
`e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Inherited construction: #16 at
`01e9e2854fe21bc0289307db580907ab8b51921b`,
`PERMUTATION_RELAXATION.md` (16 full states and 32 three-record faces).

## Frozen question before enumeration

Can that **specific complete 48-state seed**, while allowing additional
representatives, be embedded in a closed family for `(m,U,d)=(4,4,1)`?
The numeric residue labels are retained; no rank-equivariance assumption is
introduced. Every exact identity is `(q,h)`; payloads are opaque and survivor
movement compares complete identities. Repeated residues, all occupancy
layers, all legal insertions and deletions remain present. Read-only queries,
replacement and absent deletion are self-loops at these mathematical endpoints.

First examine a sound overapproximation, not another unrestricted SAT run:

1. Enumerate all 3,393 exact slot arrays.
2. Remove only states whose visible arrays conflict with a seed decoding.
3. Compute the greatest safety fixed point under all requests with one survivor
   movement, temporarily allowing conflicting nonseed decodings simultaneously.
4. If a seed is removed, retain deletion ranks and a spoiling request for every
   removed state. This would prove nonextendibility of this seed even in the
   weaker nondeterministically decoded overapproximation.
5. If all seeds remain, report this check as inconclusive. It cannot establish
   an exact decoder or a complete representation family.

Each check is bounded by 45 seconds. The input size and explicit state/edge
construction make this a small finite check, not a long solver job. No original
research branch, current Issue #19 work or old search is used.

Next theoretical question: which lower-layer obligations consume the freedom
in the S4 full/face construction, and can one charged selector or slack slot
restore a closed family with a uniform mechanism? A failure of this frozen seed
will not be described as a failure of all S4 constructions or of the unrestricted
numeric-residue model.

## Bounded selector experiment

Model change: add one explicitly visible, mutable selector bit `c`. Each
residue `q` has a fixed two-element home-0 slot set `M[c,q]`; home 1 uses its
complement. This charges one persistent bit and at most one metadata write per
operation. There is still no payload encoding or hidden history. The decoder
is local once `c` is read. Selector changes may reinterpret a location only if
the complete exact identity and opaque payload association remain correct.

Freeze slice 0 to K4's three partitions with residue 3 sharing residue 0's
partition: `(0011,0101,1001,0011)`. Enumerate all `6^4=1296` second slices with
two allowed slots per home. For each, static full-keyset coverage is a necessary
filter; survivors go through the exact safety game with all occupancy layers
and all requests. Because the selector can be changed once at an atomic
completed operation boundary, successor feasibility depends on the union of
the two exactly decoded state sets. The physical certificate must retain a
valid selector per chosen endpoint. A selected decoder could support several
representations per logical set, so no canonical-layout restriction is added.

This enumerates only this specific two-slice local family, not arbitrary
selector-dependent contextual decoders. Budget: one invocation, <=45 seconds.
If none survives, retain the exact count and smallest obstruction; do not
generalize beyond the fixed slice and balanced slot partitions.

## Reduced zero-selector synthesis, after the one-bit positive

The selected two local slices admit 697 exact arrays, but 266 pairs of arrays
have the same visible residues and disagree about residue 2's hidden homes.
Now remove the physical selector from the representation and retain that union
only as a **candidate set**. Choose an active subset with at most one exact
interpretation per visible array, containing empty and closed under every
legal request with at most one survivor move. This preserves multiple layouts
per logical set and all numeric residue/duplicate/lower-layer obligations.

`synthesize_zero.py --prepare` freezes the ordered CNF hash and counts without
solving. After root pushes that source and plan, `--run` permits one Z3 call
with a 20-second internal limit and a 40-second process limit. SAT needs an
independent exact-key closure/decoder checker. UNSAT from Z3 alone is recorded
as **unverified, no accepted negative verdict**; timeout is also inconclusive.
No repeated solve, increased budget, or hidden rank restriction is authorized
by this plan. It is a restricted candidate-family question; a positive answer
would be a full numeric `(4,4,1)` zero-selector construction, while a checked
negative could rule out only this union of two slices.

The discriminating one-bit negative control is fixed separately to slice 1
`(3,5,9,12)`. It statically represents every full four-key set but loses the
entire finite safety game. The complete elimination certificate is retained
and independently checked; that negative is about this fixed decoder only.
