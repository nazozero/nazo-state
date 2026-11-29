# Frozen initial hypotheses

Status at the initial checkpoint: proposed, not yet accepted.

## H1: lift before evaluating

Replace a scalar edge cell by an atomic affine symbol
`base XOR chi_g * delta`, carrying its operation generation `g`.
At vertex v, first XOR bases and collect equal-generation delta coefficients
over incident edges. Read a publication decision only for a nonzero
coefficient. Equal-operation internal contributions cancel before phase
observation. This relocates the repair witness into the same atomic cell as
its data; no separately advanced frontier must match an edge store.

Install while `chi_g=0`; after every path edge is installed change `chi_g` to
one; then absorb individual committed terms into their bases. Each install
and absorption should preserve the interpreted logical vector. The one phase
transition should perform exactly the requested endpoint swap.

Independent acceptance: direct-array linearizability of small SC histories,
including paused readers, two different labels and consecutive repairs;
three-vertex ghost, five-vertex four-residual and both split-publication
negative controls must remain rejected.

## H2: one generation can carry three duties

For a serial writer, `chi_g=[g <= C]` where C is one increasing committed
generation word. It may replace retained operation descriptors. The edge
generation can also be its validation identity if stable cells retain their
last generation and each generation installs/absorbs an edge at most once.
No independent per-write revision should be necessary in that finite model.

Candidate packed word: base16, delta16, generation31, active1. A stable edge
keeps its last generation, with delta zero and active zero. Initial g=0;
new g is strictly larger and never wraps. The reader collects incident words,
combines terms, conditionally reads C once, then recollects the same words.
It accepts only equal full words. All atomics are SC in this first prototype.

C is explicitly a shared publication location, and its load is charged. This
does not prove local multiwriter coordination or eliminate coherence costs.
The phase-table construction is known in spirit from descriptor protocols;
the research target is the exact algebraic cancellation and shared identity
information, not a renamed descriptor protocol.

## H3: absorption may be delayed

Explore whether already committed edge terms can be rebased only when a
later repair touches that edge. One scalar C can evaluate several old local
generations coherently. If valid, one physical install per path edge plus one
commit would suffice, without a mandatory cleanup traversal. This may trade
fewer writer stores for more queries consulting C. Prove and measure counts
before accepting; it is not a claimed performance improvement.

## Exact limits to investigate

Finite generation exhaustion, packed word width, ABA after stamp removal or
wrap, partial-install early commit, phase sampling outside the validated
interval, multiple writers with stale endpoint labels, native object lifetime,
multiple read values requiring a joint snapshot, and dynamic membership.
