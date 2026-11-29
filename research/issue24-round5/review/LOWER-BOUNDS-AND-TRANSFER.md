# Independent bounds and transfer audit for the round-five additive lift

Date: 2026-11-29, Asia/Shanghai. Parent theory: issue #24 C19
`6a6953abc6a8b16599e3af9fb6bd069d6e64a429`; hardware counterexample: issue #32
C4 `c6e756f72f40f74ea821a45642817abc6c10715a`.

This file independently checks the proposed additive lift and its model
boundaries. The probe-assisted complement construction below was proposed by
this reviewer during collaboration; its inclusion is **authorship**, not an
independent review of that construction. No finite experiment or Lean proof
execution is asserted here. Exact algebra supports the parameterized claims.

## 1. The basic invariant is correct without invertibility or nilpotence

Let `r in F^n`, `p in F^k`, `U in F^(n x k)`, and `C in F^(d x n)`.
The logical vector, retained summary and public interaction matrix are

    x = r + U p,       s = C r,       H = C U.

For any supplied `B in F^(k x d)`, the logical action

    x <- x + U B C x

is implemented exactly by

    p <- p + B (s + H p).                         (1)

All expressions on the right use the old descriptor. Substitution gives
`r+U p_new = x+U B Cx`. The raw residual and its summary do not change.
The action `I+UBC` may be singular; an inverse is neither computed nor
needed. Native increment `x_i += delta` is `r_i += delta` and
`s += delta C[:,i]`. A native point read is `r_i + U[i,:]p`.

The invariant survives arbitrary interleavings by induction. It is not a
list of pending actions. Its independent variables have fixed size `n+k`,
irrespective of history. Initialization, public matrices, metadata, all
arithmetic, source reads, and descriptor writes remain charged.

**Implementation risk:** overwriting components of `p` during a dense
matrix-vector evaluation can change later right-hand-side values. Equation
(1) requires old-state evaluation, a staged result, or a proved in-place
specialization. A rank-one update to one `p_j` has a simple safe order;
arbitrary `B` cannot silently inherit it.

## 2. Exact minimum image and source-free observation envelopes

Suppose a fixed family of logical actions is `x <- x + L_a x`, with arbitrary
native increments and all raw point queries. Restrict attention to the
following implementation model:

* the decoder is the additive chart `x=r+Up`, with fixed linear `U`;
* every bulk action leaves `r` unchanged;
* the bulk algorithm may read all of `p` and `s=Cr`, but no raw residual
  coordinate and no other value-dependent state;
* `r` is arbitrary at `p=0` (as it is under native increments).

Define

    K = sum_a im(L_a),             k_* = dim K,
    D = span_a row(L_a),           d_* = dim D.

Then `rank(U) >= k_*` and `rank(C) >= d_*` are necessary. Conversely both
minima are attained simultaneously by bases of `K` and `D`.

**Necessity.** The bulk displacement is always in `im(U)`, so `L_a r` must
be in this image for every `r`, giving the image condition. If `Cr=Cr'` at
the same `p=0`, the algorithm receives identical inputs and produces the
same descriptor change. The displacement must be correct for both states,
so `L_a(r-r')=0`. Therefore `ker(C) subset ker(L_a)`, or equivalently
`row(L_a) subset row(C)`. This indistinguishability argument permits
nonlinear computation of the new descriptor.

**Attainment.** Choose full-column-rank `U` spanning `K`, and full-row-rank
`C` spanning `D`. Write `L_a=U K_a` using a left inverse of `U`. The row
space of `K_a` is the row space of `L_a`, so `K_a=B_a C`. Equation (1)
then implements the action. The bases and factorizations are public,
charged preprocessing, not a claim of fast online basis discovery.

This is a joint, exact bound for the stated residual-fixed/source-free
model. It is not a lower bound against direct materialized state, nonlinear
charts, bulk algorithms that read raw coordinates, or algorithms that alter
the residual. Section 5 gives a particularly strong escape through one raw
read.

### Gauge information is bounded but not universally necessary

When `U` is injective, every fixed logical state `x` has exactly `|F|^k`
representations `(r,p)` over finite `F`, since each `p` forces `r=x-Up`.
The stored summary adds `d` scalar locations but no independent information:
it is determined by `r`. The gauge transformation is

    p' = p+g,       r' = r-Ug,       s' = s-Hg.

Under arbitrary native increments and `span_a im(B_a)=F^k`, every such
fiber element is reachable. To realize an increment `B_a z` to `p`, first
use native increments to choose `r` with `Cr=z-Hp`, which is possible when
`C` has full row rank. Apply the action. These increments span all desired
descriptor changes. Finally choose `r=x-Up` using native increments.

This counts the retained freedom of this construction. It does **not**
prove that every implementation needs `k` extra information coordinates:
the direct array stores just `x`, at the cost of materializing dense bulk
effects. Any universal redundancy claim would need additional locality
premises of the kind stated in the inherited one-write theorems.

## 3. Compressing descriptor-to-query interaction: rank and support differ

Suppose only the linear correction `M p` is needed by a family of summary
queries. Retain `p`, but additionally require those queries to read a cache
`z=Rp` without reading `p` directly. Let `rho=rank(M)`. Then `rho` is the
minimum linear cache dimension, and there are `|F|^rho` distinguishable
cache states over a finite field even with nonlinear exact encoding.

Indeed the query vector is `Mp`; any sufficient cache must distinguish its
fibers. Factor `M=LR` with `R` a row basis to attain the bound. Updating
one descriptor coordinate `p_j += delta` changes exactly the nonzero
positions of `R[:,j]`; query coordinate `i` reads the nonzeros of `L[i,:]`.
The factorization must therefore be judged by both supports, not rank alone.

The retained `p` already contains all this information. This is a conditional
cache lower bound under a no-direct-`p`-reads query rule, not a theorem that
every engine needs `rho` extra words. `M=I` is full rank and needs no separate
cache at all if the matching `p_i` can be read directly.

For crossing partitions, let each record have a row and a column class.
`U` selects its row tag, `C` computes column sums, and `M=CU` is the matrix
of intersection multiplicities in the field. If every row/column pair has
the same multiplicity `c`, then `M=c 1 1^T`, with rank one if `c != 0`.
One scalar `z=sum_j p_j` is sufficient. If the field characteristic divides
`c`, the interaction is zero and no `z` is required for the column query.

Arbitrary partitions do not preserve rank one. One record in each diagonal
intersection gives `M=I` and full rank. More generally every matrix over a
prime field can be represented by intersection counts in `0,...,p-1`, at
the cost of the actual number of records. Empty classes may be omitted.
Thus the uniform-grid rank collapse is a structural property to test and
preserve, not a consequence of having two partitions.

## 4. Same-span transport is not free physical basis materialization

If `U'=UT` and `C'=SC`, with invertible square `T,S`, the same state has

    p'=T^-1 p,       s'=S s,       H'=S H T.

No raw `r` reread is needed for these value transforms. There is nevertheless
descriptor arithmetic and at least the required output writes. In an
explicit matrix representation, building all of `U'` and `C'` can require
work proportional to `n` even though the latent dimensions are small.

Keeping the old matrices and bounded descriptors `T,S` avoids that explicit
rewrite, but then query/update evaluation pays for their composition. A
dense change of latent basis can destroy a sparse query row or update
column. Compressing the descriptor after every switch prevents history
growth; it does not make matrix multiplication or sparse-basis discovery
constant time. Reports must state which representation is used.

When a new summary `D r` is needed from old `Cr`, known `p`, and raw
coordinate reads `I`, exact reconstruction is possible precisely when

    row(D) subset row(C) + span{e_i^T : i in I}.      (2)

The old C19 zero-transcript argument proves necessity even for adaptive
addresses and nonlinear exact decoding. At fixed `p`, constants contributed
by `p` do not affect it. A new rank deficit of one may require `n` raw reads:
take no old summary and target `sum_i r_i`. Conversely a newly independent
coordinate functional needs only one raw read. Rank deficit measures new
information, not its physical accessibility.

## 5. A constructive escape: full coimage rank with one raw probe

This section is a new collaborative construction in this round, rather than
an independent review of another author's work. Its ingredients are the
classical systematic linear model and the additive lift above.

Over GF(2), take even `n>=2`, let `u=1` be the all-ones column, and define
the dense row family `v_j^T=1^T+e_j^T`. The rows form `V=J+I`. Since
`J^2=nJ=0` in GF(2), `(I+J)^2=I`; hence this dense row family has rank `n`.
Every individual action is

    x <- x + u (v_j^T x).                          (3)

The source-free theorem would require a rank-`n` summary cache for the full
family. Yet store only

    x = r + u p,       s = sum_i r_i.

Each action reads one raw coordinate `r_j`, then assigns

    p <- s + r_j.                                  (4)

To verify, `sum_i x_i=s` because `n` is even, and `x_j=r_j+p`. Thus
`v_j^T x=s+r_j+p`, and adding this value to `p` yields (4). A native
increment changes `r_i` and `s`; a native query is `r_i+p`. The residual may
be completely dense and arbitrary. There is no current-defect search,
sparse container, migration threshold or history-dependent term.

The field action in (3) is singular: `v_j^T u=1`, and the action kills the
`u` direction. The representation remains correct because it keeps bounded
gauge freedom rather than trying to invert the action. Arbitrary native
updates after it are still legal.

For 64 parallel GF(2) lanes, let a mask `alpha` select active lanes. The
safe scalar formula is

    p_new = p XOR (alpha AND (s XOR r_j XOR p)).

That word witness is a product ring, not GF(2^64). Reading the compact
input `(j,alpha)` is charged; it is not an arbitrary dense matrix parser.

### Exact probe-assisted criterion

More generally take injective `U`, `L_a=U K_a`, and retained `s=Cr`. Require
the bulk action to leave `r` unchanged, but permit raw probes. The minimum
worst-case number of deterministic exact raw probes for the action is

    tau(C,K_a) = min |I| such that
                 row(K_a) subset row(C)+span{e_i^T:i in I}.             (5)

For sufficiency factor `K_a=A_a C+D_a E_I`, read `r_I`, and compute
`p_new=p+A_a s+D_a r_I+K_a U p`. For necessity fix `p` and execute on
`r=0`. Let `I` be the coordinates read on that transcript. If (5) fails,
there exists `h` with `Ch=0`, `h_I=0`, and `K_a h != 0`. The adaptive
algorithm sees exactly the same summary and raw answers on `r=h`, follows
the same path, and returns the same descriptor. Injectivity of `U` makes
that wrong for one of the states. Thus the zero-transcript probe set must
meet (5), proving the worst-case bound. All persistent value-dependent
state must be counted; changing `r` or another hidden cache leaves the model.

The common cache may consequently have small dimension even when the
action family's coimage envelope has full rank. Finding such a cache with
cheap native updates and cheap per-action coefficients is a joint problem:
cache column support, action rescue support, latent correction support and
decoder support all count. The complement construction makes these supports
constant in one exact dense family; it does not solve the general problem.

## 6. Transfer to TTL and native state: exact opportunities and obstacles

The algebra changes a scalar logical state. Native payload ownership,
destruction, stable keys, borrowed-value lifetime and concurrency are not
encoded by (1). A plausible transfer stores stable payload objects once
and applies the algebra only to their queryable metadata. A lazily computed
scalar metadata value can be returned by value; it is not a reference to an
already materialized transformed payload.

For real deadline metadata `d_i=b_i+u_i^T p`, equal row vectors `u_i=u_j`
make `d_i-d_j=b_i-b_j` invariant under descriptor updates. Their internal
deadline order can therefore be maintained using only base values. If
`u_i != u_j` and `p` may vary freely in `R^k`, choosing `p` along their
row difference reverses their order. Thus equality of action rows gives
the exact coarsest partition whose pairwise order is invariant for all
parameter updates. This is a proof about the declared real-valued model;
bounded integer clocks and overflow need their own contract.

One base-minimum structure per such class would answer the next expiry by
minimizing `base_min_c+u_c^T p` across classes. This exposes the remaining
cost rather than hiding it. Dense or changing action signatures can create
many classes. Emitting or dropping `m` expired objects still costs at least
their output/destructor work. A single expiration predicate does not
justify constant-time reclamation of arbitrarily many native objects.

A compact descriptor action can become a transaction input, but publishing
a multiword descriptor consistently, validating readers and staging
user-code failure are separate proof obligations. A descriptor log can
represent the logical action only if replay has the same declared action
schema and base state; synchronous durability still requires the promised
durable boundary. None of the sequential algebra establishes those claims.

## 7. Prior art checked at primary sources

* Natarajan Ramamoorthy and Rashtchian, **Equivalence of Systematic Linear
  Data Structures and Matrix Rigidity**, ITCS 2020, pp. 35:2-35:4,
  [primary paper](https://drops.dagstuhl.de/storage/00lipics/lipics-vol151-itcs2020/LIPIcs.ITCS.2020.35/LIPIcs.ITCS.2020.35.pdf).
  It explicitly studies cached linear functionals plus raw coordinate
  probes and connects their tradeoff to rigidity. The cache-plus-sparse
  residual principle in (2)/(5) is not a new primitive invented here.
* Kumar and Volk, **Lower Bounds for Matrix Factorization**, CCC 2020,
  [primary paper](https://drops.dagstuhl.de/storage/00lipics/lipics-vol169-ccc2020/LIPIcs.CCC.2020.5/LIPIcs.CCC.2020.5.pdf),
  section 1.3. Sparse query/update factorization is established prior art.
  In particular worst-case support and total sparsity are distinct.
* AtCoder Library's [official lazy segment tree specification](https://atcoder.github.io/ac-library/master/document_en/lazysegtree.html)
  explicitly requires a closed mapping composition family and charges
  nonconstant mapping/composition oracles. Lazy action composition is an
  established mechanism, not by itself a novelty claim.

The research contribution must be assessed at the level of the stated
dynamic action model, sharp conditional bounds, simultaneous support and
transition accounting, separating constructions, and measured complete
execution path. These sources do not certify literature priority for the
combined model, and no such certification is claimed.

## 8. Future topology can expose information absent from the current rank

This is a further model-specific deduction authored in this review, not an
independent review of someone else's theorem. Suppose the correction vector
`p in F^k` is arbitrary and retained, while a cache-only observation path must
answer `(Mp)_h`. A public topology parameter `M` may change within a declared
family. The cache may be updated from itself and the topology descriptor but
may not read `p` during those changes. Hold `p` fixed for this argument.

The exact source-free future signature is the span of all rows of every
reachable `M`. If that span has dimension `d_future`, it has exactly
`|F|^d_future` future classes over a finite field. Necessity follows because
a future topology and row query distinguish any vector outside the common
kernel. Retaining a basis of the span suffices, since every reachable
query row is a fixed combination of it. This is an instance of the
inherited future-observation closure principle, not a new general principle.

In particular, suppose current `M=c 1 1^T`, but legal topology changes may
independently add any intersection entry `e_h e_j^T`. The difference between
the pre-change and post-change row-`h` observations is `p_j`. All `k`
coordinates are therefore future-observable, so `d_future=k` despite the
current rank being at most one. A cache with only the current scalar
`sum_j p_j` cannot update itself correctly under this contract without
learning additional information.

There is an immediate legal escape: `p` is already retained. Read `p_j`
when the topology acquires `e_h e_j^T`, and charge that source access and
any repaired current cache. The lower bound does not require `k` extra
words in addition to `p`. A real insertion often needs the row tag anyway
to turn an absolute value into a residual; that read can be shared rather
than charged twice.

Nor does full rank alone imply slow queries. If a current interaction has
`M=AD+S` with an explicitly cheap sparse exception matrix `S`, then

    Mp=A(Dp)+Sp


can use the low-rank cache and a few direct `p` reads per queried row. The
case `M=I+J` has full rank for even dimension over GF(2), but one cached
sum and one direct coordinate still suffice. Updating a `p_j` may either
repair materialized sparse-exception outputs, or leave them to future
reads; its column incidence and the query row support must both be counted.
This is the descriptor-level analogue of the probe-assisted raw-state
construction in section 5.

For arbitrary dynamic record membership, a single insertion changes an
intersection count by a rank-one coordinate matrix. Repeated changes can
produce arbitrary current intersection matrices. A bounded low-rank or
sparse-exception fast path therefore requires either a preserved structural
contract or charged adaptation to the current topology. Representations
may depend on current deviations, but a growing list of historical
insertions is not a bounded present-state construction. Exact concurrent
membership changes and native ownership are still outside this scalar
proof.
