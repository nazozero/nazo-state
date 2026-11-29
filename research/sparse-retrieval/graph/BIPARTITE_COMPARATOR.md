# Exact binary comparator at L=t(t−1)

This is a classical complete-bipartite incidence encoding, included to make
the read/space tradeoff of other Issue #27 encodings explicit. The exact
charged profile is derived here; there is no new-family priority claim.

Let `t>=3` and use all vertex hints of `K_{t,t−1}`. There are `L=t(t−1)`
independent raw edge words, `H=2t−1` stored hint words, and `2t−2` independent
hint words. Every raw change affects exactly two stored hints. For each
query the target raw is forbidden, plus at most `f∈{0,1,2}` other raws. Then
the exact all-target worst costs are

\[
R_0=t-1,\qquad R_1=t,\qquad R_2=2t-2.
\]

## Proof

For a hint subset selecting `i` vertices in the size-`t` part and `j` in the
size-`t−1` part, its cost, provided it separates the target and crosses no
forbidden edge, is

\[
C(i,j)=i+j+i(t-1-j)+j(t-i)-1
      =ti+(t+1)j-2ij-1.
\]

This bilinear function takes its minimum on any rectangular integer domain
at a corner (minimize one linear coordinate and then the other).

For `f=0`, the two target orientations give rectangles
`1<=i<=t,0<=j<=t−2` and `0<=i<=t−1,1<=j<=t−1`. Their corner minima are
`t−1` and `t`. A single hint at the target's degree-`t−1` endpoint attains
the smaller value.

For one forbidden edge, if the degree-`t−1` target endpoint is untouched,
its singleton hint still costs `t−1`. Otherwise the other target endpoint
is untouched and costs `t`. To force the latter bound, take target `uv`
and forbid `uv'`. In the orientation selecting `u`, equality along the
forbidden edge requires `i>=1,j>=1`, with `j<=t−2`. The other orientation
permits `i=0,j=1`. The rectangle corners give minimum `t` overall, so the
upper bound is attained.

For two forbidden edges, if an endpoint is untouched its singleton costs at
most `t`. Otherwise they must be `uv'` and `u'v`, with `u'!=u,v'!=v`.
The two forbidden components must lie on opposite sides. In either target
orientation the permissible cardinalities are exactly
`1<=i<=t−1,1<=j<=t−2`. The four corner costs are

\[
2t-2,\quad(t-1)^2,\quad(t-1)^2+1,\quad4t-7.
\]

Their minimum is `2t−2` for `t>=3`. Selecting one forbidden edge's two
endpoints attains it, and every declared query is covered. The parent's
fixed-linear-information theorem makes these exact deterministic-adaptive
worst costs as well. ∎

## Same-L comparison, not a dominance claim

At the same `L=t(t−1)`, this comparator has `2t−1` physical hint cells and
two hint writes per changed raw. Another encoding with only `t` hints must
be compared using its own read cost and arithmetic/alphabet costs. Having
fewer hint cells alone does not prove that it is faster. For `t=3,4,5`, the
complete generated profiles here are respectively `(2,3,4)`, `(3,4,6)` and
`(4,5,8)` for `f=0,1,2`.

`verify_bipartite.py` exhausts all targets and all forbidden subsets of size
at most two for those three graphs: `4,720` query instances. It compares
complete q enumeration with the inherited Rust cut evaluator, checks every
basis coefficient of each recovery identity, and retains full representative
certificates in `bipartite-comparator.json`. No timing benchmark or protected
code search is performed.
