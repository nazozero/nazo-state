# Constructive follow-up: zero mixed terms, invariant coordinates and certificates

Date: 2026-11-29. Companion to `CONSTRUCTION-TRANSFER.md`; this document leaves that reviewed report unchanged. Status: self-contained restricted deductions and explicit constructions, independently accepted at C12 in `REVIEW-CONSTRUCTIONS.md` and `REVIEW-CONSTRUCTION-EXTENSIONS.md`. No solver, benchmark or exhaustive experiment is used. No substantive originality claim is made. The aim is to turn an apparent maintenance cost into a precise algebraic question, then distinguish a proved obstruction from a limitation of one representation.

## 1. Which simultaneous updates have no mixed term?

Let `F` be a field, `x in F^n`, `y in F^m`, and let the observable auxiliary summaries be

`h_l(x,y) = x^T A_l y`, for `1 <= l <= H`.

The matrices and dimensions are fixed and publicly known. The shared-box representation in the companion report is a special case: if `h=M((E x) .* (F0 y))`, then `A_l=E^T diag(M[l,:]) F0`. Raw values can remain separately available. This is a model of algebraic metadata or summaries, not a representation theorem for arbitrary native objects.

For a simultaneous update `(x,y) <- (x+u,y+v)`, expansion gives

`Delta h_l = u^T A_l y + x^T A_l v + u^T A_l v`.             (1)

The third term is the interaction between the two changes. This elementary bilinear delta rule is prior art; for example [DBSP, Theorem 3.4](https://www.vldb.org/pvldb/vol16/p1601-budiu.pdf) gives it in incremental-view-maintenance form. The question here is when a nontrivial transaction family makes this term identically zero, and whether changing summary coordinates then removes more maintenance.

### 1.1 Exact subspace characterization and a constructive maximal partner

Let permitted update subspaces be `U=im(B)` and `V=im(C)`, with full-column-rank basis matrices `B` and `C` of sizes `n by r` and `m by s`.

**Lemma 1.** The mixed term vanishes for every `u in U`, `v in V`, and every summary iff

`B^T A_l C = 0` for every `l`.                              (2)

**Proof.** Write `u=B a`, `v=C b`. The mixed term is `a^T(B^T A_l C)b`. If the matrix is zero, it vanishes. Conversely, choosing each pair of coefficient basis vectors `a=e_i`, `b=e_j` shows every matrix entry must be zero. The condition concerns all possible transaction parameters, not just a sampled initial state.

For a fixed left-update basis `B`, form the vertically stacked matrix

`Q_U = [ B^T A_1 ; ... ; B^T A_H ]`.

Then the unique largest compatible right-update subspace is

`V_max = ker(Q_U)`, with `dim(V_max)=m-rank(Q_U)`.           (3)

Indeed, compatibility is exactly `Q_U v=0`. This gives an elementary constructive route: compute a nullspace, expose its basis as a certificate, and verify its columns by multiplication. It does not require a solver's claim of infeasibility.

Matrix assembly, elimination, coefficient storage and conversions between ordinary deltas and basis coordinates are preprocessing or update costs. A general field operation is not automatically one machine instruction. If the basis changes, its maintenance and conversion must also be charged. These costs identify work to study; they do not invalidate the algebraic elimination of the mixed term.

### 1.2 Support separation is one special case; disjoint addresses alone are insufficient

If `U` and `V` consist of arbitrary writes to coordinate sets `I` and `J`, respectively, (2) reduces exactly to `A_l[I,J]=0` for every summary. For a diagonal form, disjoint supports suffice. For an off-diagonal form such as `h=x_1 y_2`, writes to coordinate 1 on the left and coordinate 2 on the right interact despite the different coordinate labels. With correlated updates, (2) can hold even when all physical write locations overlap in coordinate labels, through genuine cancellation.

This is not permission to restrict the public transaction API. A complete implementation may use the simplified rule for an actual transaction certified to lie in `U times V`, and the full rule (1) for all other transactions. Both branches produce the same summaries of the same resulting state. Detecting membership is charged; receiving the coordinates `(a,b)` directly changes the input model and must be declared. Neither branch by itself gives linearizable publication: coherent staged values and summaries still need the engine's transaction protocol and once-only callback behavior.

## 2. A family with overlapping writes, cancelled interaction and fewer summary writes

Over `GF(2)`, consider four stored scalar values and two existing observable summaries:

`h_1=x_1 y_1+x_2 y_2`,

`h_2=x_1 y_2+x_2 y_1`.

Thus `A_1=I_2` and `A_2=[[0,1],[1,0]]`. Consider the actual correlated transaction

`u=(a,a)`, `v=(b,b)`.

Both factors can change and both coordinate positions participate. Each mixed term is `ab+ab=0`, including when `a=b=1`; the conclusion is not obtained by forcing one factor to remain fixed. The changes to the two summaries are equal:

`Delta h_1 = Delta h_2 = gamma = a(y_1+y_2)+b(x_1+x_2)`.    (4)

Now retain the invertible alternative coordinates

`z_1=h_1`,

`z_2=h_1+h_2=(x_1+x_2)(y_1+y_2)`.

For every such transaction, `Delta z_1=gamma` and `Delta z_2=0`. If `gamma!=0`, the original two separately materialized summaries both changed, whereas only one new coordinate changes. Both original observations remain exact: `h_1=z_1`, `h_2=z_1+z_2`. The invariant coordinate need not be zero and is not discarded. This removes a real maintenance dependency while preserving the two summary queries.

The construction lifts lane by lane to u64 words using XOR for addition and AND for multiplication:

`gamma = (a & (y1 ^ y2)) ^ (b & (x1 ^ x2)); z1 ^= gamma;`

This is 64 separate `GF(2)` identities. The word with these operations is not a field, so field-rank arguments must be applied to the scalar coefficient maps, not asserted for arbitrary matrices over that word algebra.

The full-state ledger remains explicit:

| Resource or operation | Required work in this simple representation |
| --- | --- |
| Stored state | Four raw words plus `z1,z2`; no saved event history |
| Initialization | Read the raw words and compute both coordinates; this is not free |
| Transaction classification | Check `u1==u2` and `v1==v2`, if ordinary coordinate deltas are supplied |
| Correlated update | Read the old factor sums, compute (4), update `z1`, and apply all four raw-word changes |
| Summary query | `h1` reads one summary; `h2` reads two summaries and XORs them |
| General update | Use (1) and update both transformed coordinates as necessary |
| Publication | Preserve the declared transaction's coherent observation and staged-panic semantics |
| Final cleanup | No residual-log flush is required; real object disposal, allocation release and durability remain whatever the surrounding contract requires |

Caching the two factor sums is possible because they are invariant under these correlated updates, but it adds two coordinates and general-update maintenance; that is a separate representation choice. The construction above does not assume them for free.

For `p` disjoint pairs, retain two summaries of this form per pair. Independent correlated updates `(a_j,a_j)` and `(b_j,b_j)` give `p` varying transformed summaries and `p` invariant summaries, for arbitrary old state. This is a parameterized exact family, not only a successful finite sample. It is a useful prospective model of synchronous metadata changes sharing a conserved parity. Whether any engine subsystem has that transaction structure is an open application question; current lack of an identified subsystem does not refute the construction.

The family's compatible total dimension `2p` is optimal. The left and right update spaces just exhibited each have dimension `p`. Among the summary matrices, let `D_j` be the diagonal identity on pair `j` and zero elsewhere. Then `sum_j D_j=I_(2p)`. In the paired-certificate construction of Section 3.1, choose `d=1`, coefficient one on each `D_j` and zero on each pair's off-diagonal matrix. The resulting `Z=I_(2p)` has rank `2p`, so every universally compatible pair of update subspaces has dimension sum at most `2p`. This supplies a matching exact certificate for the entire parameterized family, not a solver result.

The next meaningful issue is sparse compatibility: can a given summary family admit large `U,V` with sparse bases and cheap membership checks, so cancellation survives without dense conversion? Dimension alone does not answer it.

## 3. A precise connection to matrix spaces and noncommutative rank

The preceding question can be expressed using a well-studied algebraic object. Write `A=span(A_1,...,A_H)` and, for a subspace `V<=F^m`, define

`A(V)=span{ A_l v : l in [H], v in V } <= F^n`.

The ordinary coordinate pairing is nondegenerate over every field. Therefore (2) is equivalent to `U <= A(V)^perp`. Maximizing over both update subspaces gives the exact identity

`max compatible (dim U + dim V) = n + max_V(dim V - dim A(V)).`       (5)

**Proof.** For each fixed `V`, the largest possible `U` is `A(V)^perp`, of dimension `n-dim A(V)`. Add `dim V` and maximize. This proof establishes (5) directly, with no recent theorem as a premise.

In the square case `n=m`, the standard shrunk-subspace definition is

`ncrk(A)=n-max_V(dim V-dim A(V))`.

Thus (5) becomes `2n-ncrk(A)`. The definition and matrix blow-up mechanism are established prior art; see [Ivanyos, Qiao and Subrahmanyam, ITCS 2017, Sections 1.1 and 1.3](https://drops.dagstuhl.de/storage/00lipics/lipics-vol067-itcs2017/LIPIcs.ITCS.2017.55/LIPIcs.ITCS.2017.55.pdf). Equation (5) is a direct reinterpretation for simultaneous summary updates, not a claimed new general theorem about noncommutative rank.

This sum-dimension objective permits one update subspace to be zero. A useful simultaneous-update construction must additionally exhibit nonzero dimensions on both sides; the value of noncommutative rank alone does not certify that balance or sparse bases. The example in Section 2 explicitly satisfies both nonzero requirements.

### 3.1 A paired certificate that does not depend on trusting a solver

For square matrices, an exact compatible-dimension optimum can sometimes be certified by two finite witnesses:

1. A basis of `V` and the resulting space `W=A(V)`. Let `c=dim V-dim W`; choosing `U=W^perp` exhibits total dimension `n+c`.
2. A positive integer `d`, concrete `d by d` matrices `T_l`, and an exact rank witness for `Z=sum_l A_l tensor T_l` such that `rank(Z)=(n-c)d`.

**Proof of the upper certificate.** For any competing subspace `V'`, let `W'=A(V')`. The matrix `Z` maps `V' tensor F^d` into `W' tensor F^d`. Its kernel therefore has dimension at least `(dim V'-dim W')d` whenever this number is positive; the resulting rank inequality is also valid when it is nonpositive. Hence

`rank(Z) <= (n-(dim V'-dim W'))d`.

The displayed rank witness implies `dim V'-dim W'<=c`, so (5) is at most `n+c`, matching witness 1. The verifier checks basis ranks, image spans, orthogonality and the rank of a concrete finite matrix. A full-rank minor gives the needed lower bound on `rank(Z)`; an independent exact elimination can verify it. No generic UNSAT statement is involved.

The proof is valid over the stated field whenever the two witnesses are supplied. It does not assert that a small blow-up certificate exists over every field or can be cheaply found. Those algorithmic existence statements have their own field-size and representation hypotheses. For the two-coordinate example, choose `V=U=span((1,1))`, `d=1`, `T_1=[1]`, `T_2=[0]`. Then `W=V`, `c=0`, and `Z=I_2` has rank two, certifying the maximum total dimension two. Both update factors attain one dimension simultaneously.

### 3.2 What the recent subspace-design construction contributes

[Chatterjee, Ghosh, Gurjar, Raj and Thierauf, ECCC TR26-100 revision 2, 15 July 2026](https://eccc.weizmann.ac.il/report/2026/100/revision/2/download/), constructs a deterministic parallel noncommutative-rank decision algorithm. Inspected: Definitions 1.3-1.4, Lemmas 2.4-2.6 and 5.1, Theorems 5.2-5.3, Corollary 5.6. Its mechanism replaces a block symbolic matrix by a larger numerical matrix using folded Vandermonde evaluations. A folded-Wronskian determinant certifies polynomial independence; bounded folded roots exclude a false rank deficiency. This suggests a constructive search tool for (5), beyond enumerating update masks.

The evaluated matrices, evaluation points and sufficiently large field are real preprocessing/storage costs. For the paper's block parameters, `delta>=mn`, `r>m^2 n^2 delta`, `D=mn(r-delta)` already give a substantial polynomial expansion. Parallel depth does not bound serial work, machine-word cost or dynamic maintenance. The paper's full proof has not been independently replayed or formalized here; no theorem in Sections 1-3.1 depends on its acceptance. Revision 2 and its proof corrections, rather than the initial submission alone, were inspected. Current [ECCC version metadata](https://eccc.weizmann.ac.il/report/2026/100/) was checked on the research date.

The useful migration hypothesis is specific: use structural matrix-space methods to discover or certify compatible update families, then separately find sparse bases and sparse observation coordinates. Invoking an NC theorem does not supply that last locality step. A poor first basis is evidence about its representation, not evidence that compatible subspaces do not exist.

### 3.3 Calibration for an entire matrix product

There is a simple exact boundary when all entries of a product are observed. Let `U<=F^(N by D)` and `V<=F^(D by N)` satisfy `u v=0` for every `u in U,v in V`. Let `R` be the span of every row of every matrix in `U`, with dimension `r`. Every column of every matrix in `V` must lie in `R^perp`. Consequently

`dim U <= N r`, `dim V <= N(D-r)`, and `dim U+dim V <= N D`.          (6)

The bound is attained by taking all matrices whose rows lie in an arbitrary fixed `R`, and all matrices whose columns lie in `R^perp`. Both factors have nonzero update freedom if `0<r<D`. Coordinate-separated inner dimensions are only one possible basis for this construction.

This is a theorem about universal cancellation for the full product. It does not imply that every individual update pair must obey one fixed subspace decomposition, that selected summaries have the same restriction, or that dynamic state storage has a corresponding lower bound. It supplies a falsifiable calibration for proposed thin-product transfers.

## 4. A concrete redundant-coordinate elimination already present in this research

For the existing `k=3,d=1` instance, the original seven XOR hints are

`h_0 = XOR_T x_T`, `h_i = XOR_{T: i notin T} x_T`, for `i in [6]`.

Every triple `T` is omitted from exactly three coordinates, so

`XOR_{i in [6]} h_i = h_0`.

Set `z_i=h_0+h_i=XOR_{T: i in T}x_T`. The six incidence hints therefore retain exactly the original hint information: conversely `h_0=XOR_i z_i`, `h_i=h_0+z_i`. For query triple `S`, the coefficient of `x_T` in `XOR_{i in S}z_i` is `|S intersection T| mod 2`, equal to one at Johnson distance zero or two, and zero at distance one or three. Hence

`x_S = XOR_{i in S}z_i XOR XOR_{T: j(S,T)=2}x_T`.

This changes the exact representation counts as follows, before address routing, preprocessing or publication:

| Quantity | Original disjointness hints | Six incidence hints |
| --- | --- | --- |
| Stored hint words | 7 | 6 |
| Changed hints per nonzero point delta | 4 | 3 |
| Hint words in a query | 4 | 3 |
| Far raw words in a query | 9 | 9 |
| Total query value-word reads | 13 | 12 |

The raw data update remains in both columns. Algebraic elimination saves a coordinate and one hint contribution; it does not remove key routing or create a direct-array speedup.

**Attribution:** this is the established binary-intersection/incidence construction already recorded in `SPARSE-SEARCH.md` Section 5. [Blasiak, Kleinberg and Lubetzky, proof of Theorem 4.1 near page 23](https://www.cs.cornell.edu/~ablasiak/papers/bkl-beta.pdf), explicitly factors the intersection matrix through incidence vectors. The identity here is its application to the current triples and original redundant hints. It is not a new code or discovery.

The six incidence rows are linearly independent over `GF(2)`. If coefficients `a_i` sum to zero on every triple, compare `{i,p,q}` and `{j,p,q}` with two common elements outside `i,j`; this yields `a_i=a_j`. All coefficients are the same `a`, and a triple then has sum `3a=a=0`. Thus no further rank reduction preserves this entire six-dimensional hint information. That statement does **not** rule out a different five-hint fitting matrix exploiting the allowed raw side information. The five-hint/column-weight-two graphic obstruction is a separate question with its own proof/certificate record; rank six of this particular encoding cannot settle it.

There is also a sharper obstruction specifically to projecting these six hints, even when all allowed raw side information remains available. Fix a query triple `S`. Any feasible linear hint coefficient vector `q in GF(2)^6` must have `sum_{i in S}q_i=1` and `sum_{i in T}q_i=0` for every distance-one neighbor `T=S minus {a} plus {b}`. The neighbor equations force all coefficients inside `S` to share a value `alpha` and all outside to share a value `beta`: comparing neighbors with the same removed element fixes the outside values, and comparing with the same added element fixes the inside values. Each neighbor then gives `2 alpha+beta=0`, so `beta=0`; the target gives `3 alpha=1`, so `alpha=1`. The unique hint coefficient vector is therefore `q=1_S`.

Suppose only a fixed linear projection `P z` of the six incidence hints is stored. Exact recovery from this projection and allowed raw cells, even with nonlinear or adaptive decoding, requires a linear recovery equation by the same kernel/row-span argument as `SPARSE-SEARCH.md` Section 2. Its induced coefficient on `z` belongs to `row(P)` and must be this unique `1_S`. As `S` ranges over all triples, these coefficient vectors span six dimensions by the independence argument above. Hence `rank(P)>=6` is necessary. A projection of rank at most five cannot preserve the full query family, even if it is allowed to reread every permitted raw cell. This is a representation-specific obstruction; an unrelated five-hint encoding may have a different row space, so it is not excluded by this proof.

For every odd `k>=3` with `d=1` (so the original requirement `d<k` holds), the same relation converts `2k+1` disjointness hints to `2k` incidence hints and changes each nonzero point update from `k+1` hint changes to `k`; the decoder loses one hint term. Indeed, each datum belongs to `k` incidence sets and `k` complementary sets, and `k` is odd. This is an immediate parameterized instance of the same prior-art mechanism. Even `k` requires different relations; the odd-parity argument must not be applied there.

## 5. Next proof tasks and acceptance criteria

1. **Mathematical discovery stage:** for an actual shared-box summary family, write the matrices `A_l` and exhibit nontrivial `B,C` satisfying (2). Accept an exact symbolic proof or multiplication certificate. Preserve counterexamples identifying the first nonzero mixed term. No speed requirement belongs at this stage.
2. **Structural generalization stage:** seek a parameterized family with explicit sparse bases, meaningful retained observations and a matching certificate for any claimed dimension optimum. Equations (3), (5) and the blow-up witness supply independent discriminators. If only a dense basis exists in a tested construction, keep the dimension result and pose locality as the remaining question.
3. **Representation stage:** simultaneously optimize basis-coordinate conversion, the support of summary updates and recovery-query support. The two-summary example demonstrates that zero mixed terms and invariant output coordinates are separate opportunities. Study basis transitions when the permitted transaction family changes; an invariant may cease to be invariant, and the saved raw state must still support exact fallback.
4. **Prototype stage:** after a reviewed source freeze, implement the smallest safe Rust 1.100.0/Edition 2024 witness, preserving full before/after answers and charging preparation, membership tests, fallback, auxiliary writes, queries and final disposal. No new numerical experiment is part of this document.
5. **Engine-transfer stage:** identify a real metadata obligation with the proved structure while leaving native payloads available for Zero-Copy and Lazy Reading. Publication, TTL, ownership and durability require their own proofs. Their present absence limits the application claim, rather than rejecting the mathematical direction.

The next discriminating question is therefore concrete: **can a structured box family admit sparse compatible update bases and sparse invariant summary coordinates simultaneously, with a certificate separating dimension obstruction from locality cost?** This research question remains open. The current progress is a constructive model, exact examples, and independently checkable proof obligations for pursuing it.
