# Independent review of the operation-labelled orbit deductions

Reviewed `../s4/ORBIT_STRUCTURE.md`, `analyze_orbit.py`, and its retained
receipt against the fixed 79-row candidate. No new search was run.

**Verdict:** the vacancy-cycle characterization, fixed-q support lemma,
four-slot universal bridge, and specific decoder's cubic-degree statement
are correct within their explicitly stated scopes.

## Vacancy paths and support

The premise is one hole obtained by deleting q from a full arrangement, with
each surviving record transferred at most once. Under precisely that premise,
the hole visits a path of distinct records. Its endpoint is the old placement
composed with one cycle through q; conversely every such cycle is executable.
The absent q is a mathematical placeholder, not persistent metadata. Allowing
multiple holes, a temporary swap cell, or repeated movement of a survivor
would require a different endpoint family. The note does not silently apply
its characterization to those models.

The common-face equation `pi*alpha = sigma*beta` gives exactly
`pi^-1*sigma = alpha*beta^-1` under the written composition convention.
I checked the four displayed cycle-type factorizations with that convention;
they cover every remaining type in S4 and prove the d=2 universal bridge.
This is pairwise geometry for deleting/reinserting one label, with a separate
budget for each operation. It does not prove a compatible decoder or closure
across all lower/repeated-residue layers; the complete family certificate is
still required, as the note correctly states.

For the parameterized support bound, if nonidentity
`tau=alpha*beta^-1` fixes q, neither factor is identity and
`alpha^-1(q)=beta^-1(q)=r!=q`. Their supports share q and r, so their union has
at most 2d labels. The product is fixed outside that union and at q, leaving
at most 2d-1 moved labels. Thus the stated 2d-cycle fixing q is excluded in
S_(2d+1). This excludes one endpoint pair; it is not an impossibility theorem
for all larger closed representation families, nor a global lower bound for
the independent four-slot block product.

## Cubic degree and multiplicities

The comparison basis is the six fixed features `b_ij=[p_i<p_j]`, evaluated
only on the 24 rank-to-position permutations. The degree claim means the
minimum GF(2) polynomial degree agreeing on those 24 inputs. It is neither a
query/probe lower bound nor a bound for another feature basis or another
decoder family.

I independently rebuilt the full-layer home outputs from the candidate and
directly evaluated all four retained eight-permutation parity witnesses.
Every degree-at-most-two monomial has even parity on each relevant witness,
while its target home output has odd parity. I then evaluated all four
retained cubic coefficient lists on all 24 permutations. All checks passed
without importing the analysis solver or running linear algebra. The compact
receipt is `orbit-structure-review.json`.

The general cubic upper argument also holds: the conjunction of three adjacent
comparisons identifies one total order, and summing its indicators represents
any function on S4. The multiplicity/path formulas and constant-on-cosets
rejection are appropriately labelled properties of this fixed table. In
particular, its singleton home-0000 fiber precludes a nontrivial fixed group
action preserving every output fiber; this says nothing about different
decoders or actions that also change the logical homes.

No correction to the structural claims was required.
