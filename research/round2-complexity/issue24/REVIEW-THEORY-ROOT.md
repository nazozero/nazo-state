# Root review of the post-C18 theoretical continuation

Research date: 2026-11-29, Asia/Shanghai. No new code or mathematical
checker was executed for this proof-only package. The separately executed
C15 and C17 witnesses retain their own evidence and scopes.

## Authorship and independent coverage

Root read all five new theory documents completely. Root contributed the
reachable-set entropy proof and the one-probe query/influence argument to
the collaborative deductions, and therefore does not count its own reading
of those arguments as independent validation. The bounds and future-
observability researchers independently rederived them, as recorded in
`REVIEW-ONE-WRITE-BOUNDS.md` and `REVIEW-MULTIPERIOD-FUTURE.md`.

The active-coefficient, covering-rigidity, two-write graph and higher-frame
support proofs were authored by the other internal researchers. Root checked
those statements against their definitions and independently verified the
counterexamples and the applications described below. The dedicated review
files identify their additional independent reviewers. Every review remains
inside the #19/#24 investigation and public primary literature.

| Reviewed theorem source | SHA256 |
| --- | --- |
| `ACTIVE-COEFFICIENTS.md` | `3f94e8cfa7f0d0aa7cab11d6cf198455a6bab835453b0986f3980760d36c79eb` |
| `ONE-WRITE-EQUALITY.md` | `58ad997415cb1df95ec29b2dbde929b7a8e845177f00c7a9cdc7c9d6446855d7` |
| `MULTIPERIOD-TRADEOFF.md` | `60c4305dabf14a33183b6ffa6f8e9ef9c0f245afd3848c8ad54a5ba836d12075` |
| `TWO-WRITE-RIGIDITY.md` | `c3fe2cf03d64490461f6ca9db80f836293c738c21fec3d68261afd1a98a46043` |
| `HIGHER-FRAME-RIGIDITY.md` | `57b962d213c0f7070702fa482593fd817e42b9a682ff45aef994757bee5fa758` |

## Active coefficients

The reachable coefficient rows are exactly t+W, whose linear span is
P=span(t,W). Equality of all future outputs is therefore exactly equality
under a row basis of P at every residue. Known additive high updates leave
the difference between two compared states fixed. Rank and surjectivity
give rd coordinates and Q^(rd) classes; changing t within t+W leaves P fixed.
This proof covers the restricted aggregate subsystem, and the document
explicitly preserves raw source distinctions in the full interface.

The bulk operation changes the logical low array and its background by the
same delta*G, so current defects remain unchanged. A rebase preserving raw
values would instead require compensating defects. The full coefficient
formula keeps the ordinary base products, cyclic cross terms and the mixed
delta*eta*G^2 effect. Storing separate folds makes the true bulk operation
local; it does not make an expanded future contract or changed period free.

## Reachable-state equality and covering rigidity

The average-degree argument applies to the full reachable set closed under
every allowed update, with all persistent metadata counted. Equality in the
entropy chain makes the coordinates independent; equality in the logarithm
chord makes each support either a singleton or the whole field. Thus the
coordinate-face equality statement is valid for every finite field alphabet.
The resulting decoder is locally bijective, and lifting each target edge
gives equal fiber sizes. No uniform real-world history distribution is needed.

For the rigidity theorem, a target triangle must use one direction under
three-column independence. Each physical coordinate clique therefore maps
onto a full generator line. Distinct coordinates cannot map to the same line
at a vertex, because local injectivity would fail. A physical rectangle has
four distinct images: opposite-image equality would already identify two
neighbors at another physical corner. Four-column independence then forces
opposite increments to agree, including amplitude. Propagation fixes the
coordinate directions and makes each symbol permutation depend on only its
own coordinate. This proves separability without assuming linear decoding.

The binary Toffoli permutation of a complete target graph indeed gives a
state-dependent direction at the one-write endpoint, and the ternary swap
maps a physical clique to a non-collinear target clique. They correctly
exclude dropping the short-dependency premise. The adaptive affine-query
bound follows by independently changing an unread relevant coordinate in
the full reachable coordinate face.

## Multiple periods and the two-write obstruction

All folds vanish exactly on multiples of their polynomial lcm, including
repeated-root cases. The logical rank is its degree R. Source increment
columns coincide exactly modulo the integer lcm ell and cannot be distinct
nonzero scalar multiples. This yields the ell one-write endpoint. The
one-probe endpoint S and its k-change requirement use fixed first addresses
and charge any mutable routing state. The pairwise nonparallel query argument
has the full Q^2 pair range required for its counting contradiction.

For two periods, the retained-row construction has exactly R=d+e-g
independent entries. Its omitted bins use d/g+e/g-1 reads, rather than a
hidden reconstruction. The one-write constructor's stated query counts are
attained upper bounds; the report does not claim them to be optimal among
all nonlinear one-write encodings. The minimum-space two-write query theorem
has the narrower binary/linear/coprime/period-at-least-three assumptions.

Root checked the latter graph proof independently. Kernel equality follows
even for nonlinear decoders because the encoder is linear and has minimum
rank. Collapsing repeated source columns preserves the kernel relations.
Nonzero distinct binary columns of weight at most two form a simple graph,
and full rank implies it is connected. The original complete-bipartite
vertex stars are bonds. Deleting one leaves a graph in which any two edges
belong to a common four-cycle. A corresponding bond in the new graph must
isolate a vertex, since two nonempty edge-containing components cannot have
that cycle property. All original stars thereby identify all graph vertices,
including the one omitted row. That query is the parity of every stored bit.
The rank-surjective code allows every bit vector, so adaptive probing cannot
skip any bit on any input.

The a=2,b=3 counterexample was checked algebraically: storing the three
pair sums and Z=u0+v1+v2 gives left queries Z+s1+s2 and Z+s0. Its four-cell
minimum representation changes at most two cells and uses at most three
query reads. It demonstrates why the vertex-deletion cycle property cannot
be replaced by mere connectedness. An unlabeled graph isomorphism alone
would also be insufficient; original edge/query labels matter.

## Independent review of the higher-frame rigidity addendum

The face-overlap lemma handles all axis-pair cases. For equal axis pairs,
a shared i-edge between distinct translated faces requires displacement
plus or minus e_j; a shared j-edge requires plus or minus e_i, so both
cannot occur. Sharing both same-axis edges would require 2e_j=0, excluded
by L>=3. With one common axis, sharing two bases would require distinct
unit axes to be equal up to sign. Thus two distinct faces share at most
one edge, including L=3 wraparound.

In a relation involving at most four faces, one face's four nonzero boundary
entries cannot be cancelled by at most three other faces, each covering at
most one. This works over every field. Vertex columns have only the full-
support constant kernel because the edge graph is connected. Across the
two logical factors, relations split. Hence the rigidity premise holds for
every d>=2, L>=3, not only the first two-dimensional witness.

Adding all native coordinate directions preserves that premise. A selected
nonnative face or star has at least four support entries; each other same-
factor nonnative generator or coordinate unit can cover at most one of them.
Distinct stars share at most one edge because the torus graph is simple at
L>=3. If only native directions remain, they are distinct coordinate units.
Thus at most four expanded directions cannot form a nonzero relation.

The resulting exact dynamic-cell read bounds are 2(d-1) and 2 for the two
raw factors with frozen backgrounds, and 2d-1 and 3 with all native updates
included in the one-write endpoint. The fixed-background correlation is
affine on the compatible orbit, with exactly sp+sq nonzero generator
coefficients, so that query bound is also attained. The addendum correctly
does not carry this affine argument to the full native-state correlation,
which is bilinear and has additional mixed effects.

## Literature and disposition

Root opened the original periodic-difference convolution papers, the Hamming
edge-boundary paper, Hamming-cover/syndrome work, Fawcett's cube-quotient paper,
and the Wagner/ESA Whitney sources cited by the authors. The specialized
proofs do not depend on claiming new versions of those classical tools.
The inaccessible original Lindsey text is disclosed; the retained entropy
proof is self-contained and its attribution uses an inspected primary paper.

All five theory documents are accepted for this scoped, independently
reviewed research checkpoint. No new runtime evidence is asserted. The
remaining work concerns new representations outside the resolved endpoints,
joint aggregate/defect migration, richer algebra and explicit native
transaction semantics, as specified in `NEXT.md`.
