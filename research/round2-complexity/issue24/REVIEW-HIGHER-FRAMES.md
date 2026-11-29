# Independent review of higher-dimensional compatible frames

Date: 2026-11-29, Asia/Shanghai. Reviewer: the #24 future-observability
researcher, separate from the proof/checker author. Internal independent
mathematical and static-code review; no checker or benchmark was executed
for this review.

Reviewed identities:

| File | SHA256 |
| --- | --- |
| `HIGHER-DIMENSIONAL-FRAMES.md` | `5dd4030432cf7b8ed469ea0003e98e140e2a129d5b46905f3770e194408e8aa6` |
| `staged-checkers/check_higher_frames.py` | `962013a47c0d1c7b32d2f9da9dc23df42fce51cd6bf15301aa699eba55537ba3` |

Moving the checker into `scripts/` without changing its bytes preserves this
review identity.

## Disposition

**Accepted for the stated parameterized mathematical results and the revised
bounded-check source.** A finite-check coverage gap was found statically and
corrected before execution. Neither that correction nor this acceptance is
an external formal proof certification or an observed test result.

## Mathematical checks

The oriented face boundary and edge incidence agree: each signed endpoint
cancels in DB. Their translation equivariance gives B^T T_s C=0 for every
translation. Substituting x=X+Ba and y=Y+Cb yields the reported correlation
formula, including its opposite signs in the shifted face/vertex indices.
An edge belongs to two faces for every other axis and has two endpoints,
which gives the background-support bounds and the dimension-dependent native
fallback costs. The frame-transfer identity retains p and q and updates c
with the two stated terms; the mixed term vanishes by compatibility.

The circle bases z,f_i and v_0,w_i have invertible triangular change-of-basis
matrices over every field. Their split into a zero-differential complex and
explicitly contractible pairs is valid without dividing by L. Tensoring
these splits, the stated contracting homotopy cancels the later-factor
terms with the graded sign, including characteristic two. The remaining
zero-differential tensor has degree-one dimension d. This proves the
homology dimension and hence rank B=(d-1)N-d+1. Combining it with
rank D=N-1 proves the full logical-dimension formula. The direct sum is
correctly between the two logical factors, rather than an unjustified
orthogonal splitting inside one edge space.

For L>=3, the support of a face identifies both its two axes and its base
vertex. Reversing the two same-axis positions would require 2e_i=0 modulo
L, which is excluded. Vertex stars have the same uniqueness property.
Consequently the stated M projective directions are distinct, including
in characteristic two. From one physical state, their M(Q-1) distinct
logical successors require as many distinct physical successors. A fixed
array of m Q-valued cells with one changed cell has only m(Q-1) nontrivial
successors, yielding m>=M. The coefficient frame matches M **varying**
cells for the frozen-background logical family. Immutable background,
coefficient dictionaries and complete application storage are still
charged in the larger construction, as the report states. This is not
an unconstrained full-engine memory lower bound.

The two-charge support theorem follows over every field from summing
incidence inside the nonzero-support component containing the source.
The sink must belong to that component, forcing a path of at least the
graph distance. A signed shortest path attains the bound. The explicit
support restriction is essential and is not confused with the length of
an implicit endpoint description.

Finally, the canonical-path difference is the negative boundary of the
specified nonwrapping face strip. In dimension two ker B consists of
constants, so every explicit repair is -alpha*1_R+c*1. The three cases
c=0, c=alpha and all other c give exactly v, N-v and N changed cells.
Since v<=L-1 and N=L^2, the minimum is v. This includes every constant
gauge, and only bounds the stated canonical-path/explicit-frame scheme.

## Static checker review and corrected coverage

The checker constructs incidence and face matrices directly from oriented
cells, uses finite-field elimination for ranks, normalizes actual columns
for projective comparisons, and computes the original raw correlation
formula as the observation oracle. Its route checker independently builds
the two paths and strip, checks the signed boundary, and enumerates every
field constant in the claimed repair family. The bounds are finite and
the selected primes include a characteristic dividing a tested side length.

The first draft's potential values were

    a_i=i^2+3i+1,     b_i=i^3+i+2.

Over GF(2) these become the all-one face potential and all-zero vertex
potential, so Ba=Cb=0. The characteristic-two correlation checks would
therefore have exercised only the background term. This was a **static
coverage defect discovered before execution**, not a failed experiment and
not a counterexample to the theorem.

The author replaced them with nonzero values on two distinct face columns
and two distinct vertices, with coefficients +1 and -1, and added explicit
assertions that Ba and Cb are nonzero. Distinct projective face columns
cannot cancel under these coefficients, and the chosen vertex potential
is not constant. The revised source therefore exercises nontrivial
compatible updates over GF(2), GF(3) and GF(5). It also supplies the
`status: pass` output field expected by the unified runner.

The finite translation tests still use a bounded deterministic potential
and background sample, not exhaustive enumeration of all vectors. The
general theorem rests on the parameterized proof. The route check
enumerates constant gauges, whose completeness follows from that proof;
it is not an independent search over all possible nonlinear data structures.

## Remaining limits

The one-write theorem requires a finite field, fixed cell alphabet and
address set, counted persistent value-dependent metadata, and the declared
observable logical updates. Wider words, multiple writes, weaker queries,
or uncounted state change its premises. The support and strip bounds concern
explicit coordinates. None rules out a better joint implicit representation
for update, query and migration, and the report correctly preserves that
open direction.
