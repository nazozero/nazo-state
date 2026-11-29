# Information, probe and migration costs are different invariants

Date: 2026-11-29, Asia/Shanghai. Parent: Issue #24 / #19, immutable checkpoint
`2b4febf6b64767eca4e4682d3c9323e07433247f`. This is an internal independent
mathematical investigation. Only this research track and public prior art were
read. No historical experiment, other concurrent candidate, hardware benchmark
or Rust implementation was used.

**Status.** The statements below have self-contained proofs. Their elementary
linear-algebra mechanisms are not claimed as fieldwide original discoveries.
The contribution to the present investigation is a precise, executable
discriminator for proposed online quotient transitions, including the planning
problem that a rank-only account omits. The final section identifies unresolved
structural questions; a representation-specific obstruction does not reject
the research direction.

## 1. Three different meanings of a cheap transition

Let `x in F^n`, with fixed, publicly known matrices `C` and `D`. Initially the
retained auxiliary state is `s=Cx`; after a mode or query-family change the
required observations are `Dx`. Write `U=row(C)`, `V=row(D)`, and

`delta(C,D) = dim(U+V)-dim(U)`.

The same-state transition has three distinct costs:

1. **New information:** how many independent field symbols are missing from
   `Cx` if arbitrary linear measurements of `x` are available?
2. **New raw traffic:** how many original coordinates `x_i` must actually be
   read if those are the available measurements?
3. **Materialization:** how many values must be computed and written if a
   specified physical array must contain `Dx` immediately?

Even the rank of a basis difference does not identify all three. Retaining a
transform descriptor can avoid immediate physical writes, but its access,
update and eventual flattening costs then belong to the new representation.

### 1.1 Information deficit

Over a finite field `F=GF(q)`, an additional `delta(C,D)` field symbols suffice
to determine `Dx` from `Cx`: extend a row basis of `C` to a basis of `U+V`, and
measure the new basis rows. Conversely, on each fiber of `C`, the map `D` has
`q^delta` distinct values. Indeed,

`rank(D restricted to ker(C)) = rank([C;D])-rank(C) = delta`.

Any exact extra fixed-width encoding on that fiber must therefore distinguish
at least `q^delta` cases, requiring at least `ceil(delta log2(q))` bits. This
allows nonlinear encoders/decoders, but includes all value-dependent metadata
and does not supply those new measurements for free. The statement is a
conditional information requirement, not a running-time bound.

If no other value-dependent source survives, `Dx` is recoverable exactly iff
`delta=0`. This is the parent report's query-expansion criterion. If the raw
`x` survives, a transition can acquire missing information; the next theorem
identifies its exact raw-access cost.

## 2. Exact raw-coordinate supplementation, including adaptive decoders

### 2.1 Model

The algorithm receives all of `Cx` and must return the **entire vector** `Dx`
for every `x in F^n`. It may adaptively read original scalar coordinates `x_i`.
No other value-dependent state or transcript is available. For this theorem,
reading `Cx`, arithmetic and address calculation are free, so that the result
isolates new raw-coordinate traffic. Each distinct raw coordinate has cost
`w_i>=0`. Repeated reads are unnecessary. Matrices, dimensions and the costs
are fixed independently of `x`. The algorithm is deterministic and exact;
its branching and decoder need not be linear.

Define

`tau_w(C,D) = min { sum_(i in I) w_i : V <= U + span{e_i : i in I} }`.       (1)

**Theorem 1.** The optimal worst-case weighted raw-read cost equals (1).
In particular, adaptivity or a nonlinear exact decoder cannot improve that
optimum in this model. The result holds over every field.

**Upper bound.** Choose a minimizing set `I`. Row inclusion supplies matrices
`L,M` such that `D=LC+ME_I`, where `E_I` selects the raw coordinates. Read
`x_I` and return `L(Cx)+Mx_I`. A fixed nonadaptive decoder attains the bound.
Planning, storing `I,L,M`, arithmetic and reading the old summary are excluded
from (1) and must be charged in a full implementation.

**Lower bound.** Follow the algorithm on input `x=0`; let `I` be the distinct
raw coordinates it reads on that execution. Every `v` with `Cv=0` and `v_I=0`
has the same initial auxiliary state and gives the same answer to every probe
on that path. Induction over the adaptive execution implies that the entire
path and final output are identical. Exactness requires `Dv=0`. Consequently

`ker([C;E_I]) <= ker(D)`.

The annihilator identity converts this to
`row(D)<=row([C;E_I])`, precisely the feasibility condition in (1). The zero
execution costs at least the optimum of (1), hence so does worst-case cost.
No assumption about the decoder's linearity was used. This is a lower bound
for the declared source representation, not for every state-store design.

The unweighted version uses `w_i=1` and is denoted `tau(C,D)`. Let
`t=n-rank(C)` be the residual ambient dimension. Then

`delta(C,D) <= tau(C,D) <= t`.                                            (2)

The first inequality follows because one scalar read adds at most one
independent direction. For the second, supplement `U` to `F^n` with at most
`t` coordinate vectors. Both ends of (2) can be attained.

### 2.2 Sharp separations and simultaneous queries

For `C=0` and `D=(1,...,1)`, `delta=1` but `tau=n`. A single missing aggregate
can require every raw input. More generally, if `C` retains the first `n-t`
coordinates and `D` sums the remaining `t`, then `delta=1` and `tau=t`.
Thus existing state can have arbitrarily large rank while one new direction
still costs the full residual codimension in raw traffic.

For `C=0` and two rows `D=(1,1,0);(0,1,1)`, the new information dimension is
two, each query separately costs two raw reads, and joint migration costs
three raw reads. Counting independent new rows is insufficient; summing
separate query costs also overcounts shared input traffic. Formula (1) is a
common-support problem for the entire new observation space.

A query family is not automatically one joint query. If it is only required
to answer one requested row at a time, its worst-case cost is the maximum
of the individual-row optima, not the joint optimum in (1). A migration that
eagerly builds all new coordinates has the joint obligation.

### 2.3 Charging old summaries as well

The same proof gives a useful weighted extension. Suppose accessible memory
contains arbitrary fixed linear measurements `a_j x`, with nonnegative read
costs `c_j`, and no other value-dependent source. The minimum worst-case exact
cost to return `Dx` is

`min { sum_(j in J) c_j : row(D) <= span{a_j : j in J} }`.                 (3)

Use the zero execution for necessity and linear recombination for sufficiency.
Setting the accessible rows to those of `[C;I_n]` charges old-summary reads
and new raw reads together. Formula (3) does not make arithmetic, coefficient
retrieval or preprocessing free in a real algorithm; it only separates probes
from those other costs. Changing the public operation to return less
information changes `D` and must be stated.

### 2.4 Attribution

This is an elementary extension of known systematic-linear-data-structure
reasoning. Natarajan Ramamoorthy and Rashtchian, *Equivalence of Systematic
Linear Data Structures and Matrix Rigidity*, ITCS 2020, §1.1–1.2, define free
access to stored linear redundancy plus charged raw bits, and prove the
Hamming-distance characterization in Theorem 1. Their proof uses a vector in
the annihilator to construct indistinguishable inputs. The present statement
makes fixed `C`, joint vector output, nonnegative measurement costs, arbitrary
fields and adaptive nonlinear exact decoding explicit. Those extensions and
the transition interpretation should not be advertised as inventing the
underlying method. [Original PDF](https://drops.dagstuhl.de/storage/00lipics/lipics-vol151-itcs2020/LIPIcs.ITCS.2020.35/LIPIcs.ITCS.2020.35.pdf).

## 3. Finding the best transition is a separate computational problem

### 3.1 One new row is coset-leader optimization

For one desired row `d`, (1) specializes to

`tau(C,d) = min_(c in U) wt(d-c)`.                                        (4)

For any `c`, read the support of `d-c`; conversely any feasible `I` permits
`d=c+r` with `c in U` and `supp(r)<=I`. This proves (4) directly.

Let `H` be a full-row-rank parity-check matrix with `ker(H)=U`, identifying
row vectors with column transposes as needed. Then

`tau(C,d) = min { wt(r) : H r^T = H d^T }`.                               (5)

The decision version of (5) is the classical binary coset-weight/syndrome
decoding problem. The reduction also works in the opposite direction: given
`H,s,k`, solve `Hd^T=s`. If no solution exists the instance is immediately
negative; otherwise compute a basis `C` of `ker(H)`, and ask whether
`tau(C,d)<=k`. Hence optimizing the number of raw coordinates for arbitrary
binary input matrices is NP-hard; its decision version is in NP by supplying
the support and row-span certificate. This holds even when `delta=1` on the
nonzero-syndrome instances. Removing zero syndromes does not remove the
hardness: those instances have the immediate optimum zero.

Berlekamp, McEliece and van Tilborg's 1978 paper establishes the classical
coding hardness premise. Its author-archive record and publisher metadata
were inspected; the archive's scanned PDF download redirected to an
unavailable object, so no local complete replay of that paper is claimed.
The equivalence (4)–(5) and the polynomial reduction above are proved here.
[Author archive](https://authors.library.caltech.edu/records/aw9vs-ann16),
[DOI](https://doi.org/10.1109/TIT.1978.1055873).

This is a worst-case planning obstruction under the usual unresolved
`P != NP` assumption for excluding a polynomial exact planner. It is not an
unconditional exponential time lower bound, does not make witness checking
hard, and does not forbid a fast explicit family. In particular, rank
minimization and locality minimization are different tasks.

### 3.2 An exact parameterized planner in residual dimension

The hardness statement suggests a positive parameter. Let
`pi:F^n -> F^t` be a fixed surjective linear map with kernel `U`, and set
`g_i=pi(e_i)`. Computing and storing `pi` is preprocessing. For a new scalar
query, the target is `b=pi(d)`.

For a finite field, use a graph on `q^t` states `z in F^t`. For each coordinate
`i` and each nonzero scalar `alpha`, add the edge

`z -> z + alpha g_i` with cost `w_i`.

A shortest path from zero to `b` has exactly the cost in weighted (5). Every
coordinate representation yields a path. Conversely, combine all occurrences
of a repeated coordinate into one coefficient; cancellation deletes it, and
otherwise its single cost is no larger than the sum of its nonnegative
occurrence costs. Thus a path cannot beat the minimum weighted support.

For unit costs, breadth-first search visits at most `q^t` vertices and examines
at most `n(q-1)q^t` edges. General nonnegative weights permit Dijkstra. Basic
vector arithmetic costs another `O(t)` field operations per edge unless packed
or precomputed. Distances and backpointers take `O(q^t)` entries, apart from
the generators and coefficient maps. The graph and distances depend on `C`
and access costs, not on `x` or the history that produced it. A fixed-`C`
planner can be reused for arbitrarily many state updates; a changed `C` may
require new planning. This is a familiar syndrome-space search, not a new
general decoding algorithm.

### 3.3 Joint output requires a subspace planner

For multiple rows let `W=pi(V)`. Condition (1) becomes

`W <= span{g_i : i in I}`.                                                (6)

There is an exact finite search on quotient subspaces `Z<=F^t`, starting at
zero and adjoining one generator at a time. An edge
`Z -> Z+span(g_i)` costs `w_i` when the span grows. Stop upon reaching any
`Z` containing `W`. A minimum solution never needs a generator already in
the span, because costs are nonnegative. Thus an optimal set of generators
has an ordering represented by this acyclic subspace graph. Conversely every
path is a feasible coordinate set once its final span contains `W`. Shortest
path therefore solves (6) exactly.

There are at most

`N_t(q) = sum_(j=0)^t GaussianBinomial(t,j;q)`

subspaces. For fixed `q`, this is `q^(t^2/4+O(log t))`; the weaker bound
`q^(t^2/4+O(t))` also suffices. There are at most `n N_t(q)` span-extension
attempts, each handled by a canonical basis and ordinary elimination.
Only reachable spans need to be generated. This proves a bounded exact
algorithm for small residual dimension, not an efficient general online
algorithm. In particular, the hard case `delta=1` may have large `t`.

Certificates are small even when planning is expensive: provide the selected
coordinates and coefficients expressing each row of `D` through `C` and those
coordinates. Verifying optimality needs additional evidence, such as complete
distance labels or an independently checked exhaustive lower certificate.
An unsuccessful heuristic search is not a lower-bound proof.

## 4. Zero information deficit can still require many physical writes

Take `C=I_n`. Let `v=(0,1,...,1)^T` and

`T=I_n+v e_1^T`.

Because `e_1^T v=0`, `T` is invertible, with inverse `I_n-v e_1^T` over any
field. Therefore `row(TC)=row(C)` and the information deficit is zero. The
matrix difference has rank one. Yet, when old auxiliary coordinates `s=x`
must be replaced **in the same fixed slots** by `z=Ts`, each slot `i>=2`
changes by `s_1`. On every input with `s_1!=0`, at least `n-1` scalar stores
are necessary. This is an exact physical-materialization lower bound in this
layout; neither `delta=0` nor `rank(T-I)=1` bounds it by a constant.

Keeping `s` and a public description of `T` avoids these writes. A coordinate
query `z_i` then reads at most two old coordinates. However, a point update of
the semantic coordinate `z_1` changes `s` by
`T^-1 e_1 * a = (e_1-v)*a`, with support `n`; other point updates have support
one. The new representation moves cost between operations. A claimed dynamic
improvement must state which update coordinates arrive at the API, as well as
which coordinates are queried. It is legitimate to search for a better third
representation; this witness only rejects rank-only transition accounting.

Brody and Larsen's *Adapt or Die*, Lemma 3.3, gives the corresponding known
fixed linear-data-structure/depth-two-circuit wire correspondence: update
fanout and query fan-in both contribute to circuit size. A rank statement
does not establish small wire complexity. We inspected the original model
definitions and Lemma 3.3; its bit-cell, memoryless linear model must not be
silently extended to arbitrary adaptive storage engines.
[Original PDF](https://theoryofcomputing.org/articles/v011a019/v011a019.pdf).

## 5. Certifying a structured update also has an exact access cost

Suppose a proposed fast path accepts precisely deltas `u` in a fixed linear
subspace `K<=F^n`. The input is a fully arbitrary coordinate array `u`; the
algorithm must decide membership exactly by reading its entries. Let

`J = {i : e_i notin K}`.

**Theorem 2.** The optimal deterministic worst-case number of coordinate
reads for membership is `|J|`, even for adaptive nonlinear decision
algorithms. With nonnegative coordinate weights it is `sum_(i in J) w_i`.

**Proof.** On zero input, every coordinate in `J` must be read: otherwise
the nonmember `e_i` follows the identical zero execution. Conversely, every
coordinate outside `J` spans a direction contained in `K`. Deleting those
coordinates from an input does not change membership, because their sum is
in `K`; read `J` and decide membership of the restricted vector. Arithmetic
and preprocessing are free in this probe statement. Equivalently, `J` is
the union of supports of all parity checks in `K^perp`.

For example, a single full-support parity constraint has codimension one
but requires all `n` input coordinates in the worst case. Sparse basis
columns of `K` do not by themselves make arbitrary-array membership cheap.
If updates instead arrive as a sparse list of changed coordinates with
known-zero omissions, or as valid basis coefficients, the input model is
different and this bound need not apply. Such representations are legitimate
candidate APIs, but cannot silently replace arbitrary-coordinate input in a
comparison. The theorem is an elementary adversary argument, not a new
general decision-tree lower-bound technique.

## 6. Prior-art checks relevant to further construction

| Source inspected | Relevant established mechanism | Consequence for this research |
| --- | --- | --- |
| Natarajan Ramamoorthy–Rashtchian, ITCS 2020, §1.1–1.2, Theorem 1 | Systematic linear redundancy, Hamming distance, indistinguishability | Attribute the mechanism behind (1) and (4); new structure must improve a specific dynamic family. |
| Brody–Larsen, Theory of Computing 2015, model definitions and Lemma 3.3 | Fixed linear dynamic structures correspond to depth-two linear circuits | A generic sparse factorization is existing theory; transformed support and decoder wires remain charged. |
| Berlekamp–McEliece–van Tilborg, 1978, primary metadata and abstract; full scan unavailable here | General binary decoding decision problem is NP-complete | Exact generic optimal supplementation planning inherits this known obstacle; small certificates remain easy to check. |
| Kiefer, arXiv:2009.01217v1, Sections 1–4 | Forward/backward spans and exact weighted-automaton minimization | Future-observation closure and invariant quotient spaces have established automata ancestry; an application needs new structural locality. |
| Budiu et al., PVLDB 16(7), 2023, Theorem 3.4 | Exact bilinear finite-difference rule including the mixed term | Cancelling a mixed term needs a proved update-family identity; the delta expansion itself is prior art. |

Kiefer's notes explicitly describe their results as known and provide a unified
linear-algebra proof presentation; no novelty should attach to a renamed
reachable/observable span.
[Versioned full text](https://arxiv.org/html/2009.01217v1).
DBSP's Theorem 3.4 gives the bilinear incremental rule and its equijoin
specialization. The paper reports Lean checking, but no dependency closure or
proof checker was executed here.
[Original PDF](https://www.vldb.org/pvldb/vol16/p1601-budiu.pdf).

No broad claim about the latest state of rigidity or coding complexity is
required by these deductions. The relevant statements are the named historical
results, their inspected scopes, and the explicit proofs above.

## 7. Concrete construction questions left open

1. Identify shared-box or bilinear families for which `g_i=pi(e_i)` has a
   bounded-width decomposition. A small `delta` alone cannot justify a cheap
   planner, but small `t`, a tractable generator geometry or a supplied sparse
   certificate can.
2. Seek a basis family whose derivative columns, query rows and transition
   witnesses all have controlled support. Provide full normal-coordinate
   classification costs; basis coefficients supplied as input change the
   contract and should be a separate API experiment.
3. Measure a **joint transition** using (6), rather than summing independent
   scalar optimums. Shared supports are a concrete source of recoverable work
   that rank-only or per-query accounting misses.
4. For deferred transforms, prove a history-independent normal form with
   bounded query/update overhead. The shear example shows why mere low rank
   of each transform is insufficient if transforms are left as an ever-growing
   descriptor chain.
5. Preserve native payload identity outside the linear metadata model. These
   theorems neither compress arbitrary native values nor publish concurrent
   transactions atomically. Those missing applications are later research
   obligations, not reasons to discard a valid local construction.

## 8. Verification plan and recovery

All main statements have proofs above and require no numerical test as a
premise. An optional bounded checker can independently compare (i) direct
indistinguishability on all small binary inputs, (ii) coset-weight minimization,
and (iii) quotient-subspace shortest paths. Freeze its source before running;
retain only aggregate case counts, hashes and failures. Do not rerun the
parent's 228-case timing matrix or its graphic-certificate producer.

No claim of a full engine speedup, completed research program or original
general coding theorem is made. The next scientifically useful result is an
explicit changing family with sparse witnesses and a charged construction
algorithm, or a counterexample identifying exactly which further property is
needed.
