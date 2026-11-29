# Independent review: one-write multiplicity, rigidity and query costs

Date: 2026-11-29. Reviewer: `independent_bounds`; document author:
`sparse_compatibility`. The reachable-set entropy argument originated with
the coordinator and was independently checked by this reviewer. The review
does not claim independence for the originator's own reading.

Reviewed document: `ONE-WRITE-EQUALITY.md`.

Reviewed SHA-256:
`58ad997415cb1df95ec29b2dbde929b7a8e845177f00c7a9cdc7c9d6446855d7`.

The author changed only the date-line timezone label from UTC to
Asia/Shanghai after the first review. The recorded hash includes that
metadata correction; the reviewed mathematics did not change.

**Decision:** accepted as self-contained proofs in the declared finite-field
cell model. No checker, experiment or source-code execution was performed
for this review. The general Hamming-graph and covering tools are prior art;
this acceptance makes no literature-wide originality assertion.

## Reachable-state information

For uniform `X` on the finite reachable set, its conditional coordinate
distribution is uniform on each coordinate fiber. The identity between
fiber sizes and induced degree is therefore exact. The logarithm lies
above its chord on `[1,Q]`, giving the claimed first entropy inequality;
the chain rule and conditioning give the second in the correct direction.

In the equality case, zero conditional-entropy differences force the first
coordinate to be independent of the rest, then the second after removing
the first, and so on. The support is a product. Strict chord inequality
for intermediate fiber sizes makes each marginal fixed or full. Thus the
coordinate-face equality classification is valid for every prime-power
alphabet, including `Q=2`.

Every declared nonzero logical increment needs a different physical
neighbor from a fixed physical state. Reachability closure is explicitly
assumed, all persistent metadata is counted, and all amplitudes are legal.
The induced-degree bound then yields `|A|>=Q^M`, regardless of the number
of physical slots. This proves the canonical impossibility when `M>r` and
the average multiplicity bound. The document correctly distinguishes that
average from a uniform-fiber assertion. The conditional-entropy version
uses a mathematical uniform distribution on `A`, not an assumption about
real update histories.

At equality, the free-coordinate face has degree exactly `M(Q-1)`.
Every physical neighbor must realize a distinct required logical neighbor;
this proves a locally bijective covering. Reversing a logical edge gives
a bijection between its two physical fibers, and connectedness makes all
fibers have size `Q^(M-r)`. The matching coefficient frame is closed and
reaches every coefficient vector, so its attainment claim is exact.

## Counterexamples and conditional rigidity

The binary nonlinear target permutation is involutive and changes the
effect of the physical `(1,0,0)` coordinate according to the second
logical component. The ternary transposition sends the stated physical
line to three noncollinear points. Both are valid coverings because their
target graphs are complete. They rule out unconditional linearity and
unconditional identification of physical cliques with projective lines.

With independence of every four or fewer distinct directions, the positive
proof fills precisely those gaps. A target triangle lies in one generator
line. Each physical coordinate clique maps bijectively to a complete such
line, so different physical coordinates use different directions locally.
The image of a physical square has four distinct vertices by local
injectivity; that fact is proved, not inferred from an arbitrary graph
homomorphism. The four-edge relation then forces opposite increments to
match. Propagating across squares yields a global direction permutation
and independent per-coordinate symbol bijections. The scalar functions
need not be field-linear when `Q>2`, as the theorem correctly allows.

The affine-query lower bound now follows by changing any unread physical
coordinate with a nonzero query coefficient. All combinations of the free
coordinates are reachable; the adaptive transcript stays fixed while the
true answer changes. This works on every input path, rather than only a
chosen zero state. Reading exactly those coordinates attains the variable
cell count; static parameters and computation remain separately charged.

## Application checks

For the two-dimensional torus, each of the face and vertex families has
only its full-support constant relation. Since `N>=9` and the factors are
independent, any four directions in the combined family are independent.
Every original edge depends on exactly two variable potentials. For fixed
backgrounds, bilinear compatibility makes each translated correlation an
affine functional with exactly `nnz(p)+nnz(q)` nonzero generator
coefficients. The corresponding read lower bounds and the frame's
attainment therefore follow from the proved endpoint rigidity.

Adding all native edge increments enlarges the logical state to both full
edge arrays. Native directions have support one and cannot coincide with
face or vertex directions. The displayed full direction count and its
one-write frame attainment are correct. The mutable derivative/correlation
caches are explicitly excluded from that one-total-write implementation;
its direct correlation cost is charged as `O(d^2 N)` in general dimension.
No fast-cache update is silently counted as free.

## Prior-art verification and boundaries

This reviewer independently inspected Section 1 of the Azizoğlu–Eğecioğlu
primary paper identified in the document, including its equal-factor
Hamming-graph attribution to Lindsey. The 1964 original full text was not
available. That limitation is stated, and the entropy proof is complete
without borrowing an uninspected result. The other covering references
were checked by their document author; this review instead verifies the
supplied covering and rigidity arguments directly.

The conclusions require a fixed finite `Q`-symbol alphabet, the declared
update graph, exact observations and counted persistent state. They do not
extend automatically to larger packed words, free mutable query selectors,
hidden raw copies, changed update contracts, or arbitrary multiwrite
representations. They require bounded representational multiplicity at the
one-write endpoint, not an event log or memory growing with history.

