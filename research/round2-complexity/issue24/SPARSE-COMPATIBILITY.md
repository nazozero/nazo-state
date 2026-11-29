# Sparse compatible frames: a connected construction and exact one-write cost

Research date: 2026-11-29, Asia/Shanghai. Parent: Issue #24, inheriting C13
`2b4febf6b64767eca4e4682d3c9323e07433247f` of Issue #19. Scope: this
investigation only. No old experiment, other concurrent research candidate,
engine benchmark or timing comparison is used.

**Status at source freeze:** self-contained mathematical deductions and a new
safe Rust witness are ready for independent review and execution. Source is
`prototype/src/hodge.rs`. Execution results belong to the subsequent checkpoint,
not to this source-freeze claim. The construction works for every side length
`L>=3` and over any field; the Rust witness uses prime fields. Its claims are
about exact scalar metadata. Native payload ownership, changing key sets,
concurrent publication, TTL and persistence are not implemented here.

## 1. Attribution and the new question

Boundary/coboundary orthogonality, discrete potentials and discrete exterior
calculus are established mathematics. Desbrun, Hirani, Leok and Marsden,
[*Discrete Exterior Calculus*, arXiv:math/0508341v2](https://arxiv.org/pdf/math/0508341),
Definitions 5.4--5.7, explicitly give `boundary boundary=0`, dual coboundaries
and the corresponding discrete Stokes identity. Those definitions, not a
recent unverified mathematical claim, are the starting point below. Our square
cell formulas are proved directly, without needing the paper's metric, Hodge
star or analytic convergence results.

Local update and decode costs are an existing coding/data-structure subject;
see Chandran, Kanukurthi and Ostrovsky,
[*Locally Updatable and Locally Decodable Codes*](https://web.cs.ucla.edu/~rafail/PUBLIC/159.pdf).
Their error-correction/Prefix-Hamming setting is different from the noiseless
exact state model here. Gilboa and Weber,
[*Lower Bounds on FSS from Dynamic Data Structures*, ITCS 2026, Section 3](https://drops.dagstuhl.de/storage/00lipics/lipics-vol362-itcs2026/html/LIPIcs.ITCS.2026.71/LIPIcs.ITCS.2026.71.html),
explicitly distinguish charged writes from otherwise unrestricted update
computation. We inspect that model definition; none of their FSS reductions or
range-searching bounds is a premise of the local counting proof below.

The contribution to this investigation is the **complete charged construction**:
all translated bilinear correlations, all original coordinate queries, sparse
compatible updates, exact unrestricted fallback, and local frame transfers are
handled together. The companion theorem identifies exactly when unobservable
frame redundancy is necessary for a one-cell update guarantee. These are local
research results, not a certified claim of fieldwide novelty. No Lean proof is
claimed. The algebraic identities and the elementary Hamming-neighborhood
argument must not be advertised as newly invented subjects.

## 2. A connected family of compatible bilinear observations

Let `G=(Z/LZ)^2`, `N=L^2`, `L>=3`. Indices are modulo `L`. There are `2N`
oriented edges: horizontal `h_z: z -> z+e_x` and vertical
`v_z: z -> z+e_y`. All vector spaces below are over a field `F`.

For face coefficients `a in F^G`, define the edge vector `B a` by

```
(B a)_h(z) = a_z - a_(z-e_y)
(B a)_v(z) = a_(z-e_x) - a_z.
```

Thus one face coefficient changes four edges: the counterclockwise oriented
boundary of a square. For vertex coefficients `b in F^G`, define

```
(C b)_h(z) = b_(z+e_x) - b_z
(C b)_v(z) = b_(z+e_y) - b_z.
```

One vertex coefficient changes the four incident edges, with orientation signs.
Let `D=C^T` be the edge-to-vertex incidence matrix. Direct cancellation at each
vertex gives `D B=0`, hence `B^T C=0`.

For every translation `s in G`, define `(T_s w)_o(z)=w_o(z+s)` for each edge
orientation `o`. The same notation denotes translation of face or vertex
arrays. The displayed formulas give `T_s C=C T_s` and `B^T T_s=T_s B^T`.
Consequently

```
B^T T_s C = 0                                         (1)
```

for **all N translations**, not just one scalar pairing.

The complete observations are every edge coordinate of both `x,y in F^(2N)`
and all correlations

```
H_s(x,y) = x^T T_s y,                  s in G.         (2)
```

This family is connected: neighboring face boundaries share edges, vertex
updates overlap them, and the nonzero translations pair coordinates throughout
the grid. It is not the old direct sum of independent two-coordinate pairs.
Equation (1) certifies compatible simultaneous changes `x+=B u, y+=C v` for
arbitrary, independently chosen `u,v`. This is a coefficient identity for all
states and update amplitudes, not sampled cancellation.

### 2.1 Dimensions and the scope of the compatibility claim

`B a=0` forces equality across both neighboring face directions, so on the
connected torus `ker B=span{1}`. Likewise `ker C=span{1}`. Therefore both images
have dimension `N-1`; together the two factors have `2N-2` independently
variable scalar degrees of freedom. This proof also holds when the field
characteristic divides `L` or `N`: it uses equality along edges, not division by
`N`, a positive-definite inner product or an inverse Laplacian.

The full cycle space has two further topological directions on a torus. They
are not silently declared to be face boundaries. Our sparse fast-update family
is the contractible boundary space and the coboundary space. Arbitrary edge
updates remain possible through Section 4; the main family is not asserted to
maximize compatible dimension for all `T_s`.

## 3. Store potentials and current defects, not update events

Retain the exact representation

```
x = X + B a,              y = Y + C b,                (3)
p = B^T Y,                q = C^T X,
c_s = X^T T_s Y.
```

`X,Y` are current background/defect vectors, not saved event transcripts.
They may initially be sparse. Expand (2), use (1), and move the fixed operators
across the pairing:

```
H_s = c_s + a^T T_s p + q^T T_s b
    = c_s + sum_(t in supp p) p_t a_(t-s)
          + sum_(t in supp q) q_t b_(t+s).             (4)
```

All original edge queries remain exact by the four local formulas in (3): each
reads one background value and two adjacent potentials. No original scalar
identity is replaced by a hash, fingerprint, probabilistic answer or lossy
summary.

A face-generator update `(z,delta)` changes only `a_z`. A vertex-generator
update changes only `b_z`. Neither touches `X,Y,p,q,c`; the cancellation is
structural, independent of the opposite factor's accumulated potential. A query
reads only the potential entries named in (4), so it does not traverse updates
to unrelated faces/vertices. Repeated updates combine in their current scalar
coefficient; exact cancellation removes their effect. No step has a cost
proportional to the number of past events, and no final log drain is required.

### 3.1 Support and actual storage

Let `k_X=nnz(X)`, `k_Y=nnz(Y)`, `s_p=nnz(p)`, `s_q=nnz(q)`, and `s_c=nnz(c)`.
Each edge has two incident faces and two endpoint vertices, giving

```
s_p <= min(N,2 k_Y),       s_q <= min(N,2 k_X),
s_c <= min(N,k_X k_Y).                                (5)
```

The last inequality follows because each pair of nonzero background edges of
the same orientation contributes to exactly one translation; cancellations can
only shrink support. Store only nonzero entries in the five sparse maps, with
exact indices. The representation contains `2N` potential field symbols plus
`k_X+k_Y+s_p+s_q+s_c` map values and their keys/routing/allocator metadata. These
latter items are real space. The potentials have two scalar redundancies
(constants); Section 6 proves why one-write support cannot simply erase them.

For a fixed sparse background with bounded `k_X,k_Y`, preparation takes
`O(N+k_X k_Y)` scalar/dictionary operations, storage is `2N+O(1)` field
symbols plus fixed-size support metadata, generator updates use one potential
write, edge queries use a constant number of accesses, and each of the `N`
correlation queries uses `O(1)` accesses. All bounds are independent of history
length. In a word-RAM reading, field arithmetic, index arithmetic and map lookup
must be implementable in the declared word model. Over an arbitrary abstract
field these are counts of field operations and accesses, not CPU instructions.

That preparation bound assumes distinct, nonzero input entries (or an already
normalized map). The witness constructor also accepts repeated entries, adding
their values exactly. If the supplied lists have lengths `r_X,r_Y`, it must
read all of them; its actual initialization uses
`O(N+r_X+r_Y*(k_X+1))` scalar/support/dictionary operations, where `k_X`
is the support after the x list is processed. Dictionary logarithms and input
aggregation are additional to the normalized-list bound, not free work.

The Rust witness deliberately uses `BTreeMap` for exact sparse keys. Its map
lookups/updates cost `O(log(2+K))` with the relevant current map size `K`;
iteration over a map costs its support size. It does not pretend those probes,
comparisons, allocations, or deletions are free. For bounded supports the costs
remain constant with respect to `N` and history length. Raw native-object
Zero-Copy is not inferred from this scalar witness; the compatible path itself
performs no allocation and does not materialize a vector of edge updates.

### 3.2 Comparison against an informed eager representation

A raw representation needs `4N` scalar edge cells. Adding all individually
materialized correlations gives `5N`. An informed eager implementation can
already use (1) and sparse `p,q` to change only the affected correlations under
a generator update; charging it `N` output writes unconditionally would be
unfair. It updates four raw edges per generator and the nonzero affected
correlation entries. It has one-cell raw and correlation queries.

The potential representation saves raw storage and raw update writes while
keeping queries constant when the background supports are bounded. Correlation
queries pay `s_p+s_q` potential reads and a lookup of `c_s`; they need not beat
the eager representation's one-cell query. We have not proved that all three
costs can be strictly improved against an optimal competing representation.
The result is a positive simultaneous-locality construction with an honest
tradeoff, not a hardware ranking.

## 4. Unrestricted edge updates and exactly charged fallback

The public logical state need not reject an arbitrary edge delta. Change the
corresponding background coordinate and retain the same potentials. If
`X_e += delta`, then `q` changes at the two endpoints of `e`, and

```
Delta c_s = delta * Y_(e translated by s).             (6)
```

Only translations matching a currently nonzero same-orientation edge of `Y`
need a map update. Thus the arithmetic/support work is `O(k_Y+1)` plus map costs.
Similarly `Y_f += epsilon` changes `p` at two faces and touches at most
`k_X` old-background correlations.

For a simultaneous pair of arbitrary edge changes, expansion adds both old
linear contributions and the mixed term `delta*epsilon` at the unique shift
mapping `e` to `f`, if their orientations agree. Sequentially applying the two
background-update methods charges this cross term exactly once by using the
updated first background on the second operation. The Rust witness is a
single-threaded, exclusive-borrow component; this arithmetic sequencing is not
a concurrent publication theorem.

Zero-valued map entries are removed. The space bound (5) depends on current
background support, not on the number of updates or past nonzero entries.
Adversarial general updates can make these supports dense. Correlation-query
cost then grows to `O(N)`, the maps and potentials can occupy more space than a
raw array, and general updates may touch `O(N)` summary entries. This is the
exact fallback price; it is not hidden behind the fast-path contract.

These costs also expose a distinction: many arbitrary edge deltas can combine
into a boundary/coboundary that could be absorbed into the potentials. A
particular representation may retain too many defects even when the final
logical state admits a sparse background. Section 5 gives cheap *specified*
local absorptions; discovering a globally sparse background or solving for a
new potential from an arbitrary raw vector is not free and is still open.

### 4.1 Input classification is part of the model

The one-write fast operation receives `(generator kind, site, delta)` directly.
This is an explicitly declared input representation. A sparse list claiming to
be one face/vertex update can be checked against its four signed edges after
reading and validating the list, including duplicate entries. An arbitrary
`2N`-coordinate input cannot in general be certified by peeking at four cells;
unread coordinates may contain an incompatible delta. If it is an unrestricted
sparse list of `k` changes, read all `k` entries and apply the fallback, charging
its support/dictionary costs. There is no uncharged membership oracle or
coordinate conversion. The independent exact-classification theorem is in the companion
`BOUNDARIES-AND-PRIOR-ART.md`, Section 5, with its review recorded separately.

## 5. Local frame transfer without a growing change-of-basis log

An actual change of background can preserve every logical value. For any face
vector `r` and vertex vector `t`, set

```
a' = a-r,       X' = X+B r,
b' = b-t,       Y' = Y+C t.                           (7)
```

Then (3) is unchanged. Compatibility gives

```
p' = p,         q' = q,
c'_s = c_s + r^T T_s p + q^T T_s t.                  (8)
```

There is no mixed `r,t` term for any translation. For one nonzero face
coefficient `r_f=delta`, (7) changes one potential and at most four background
entries, while (8) touches exactly the nonzero coefficients
`delta*p_(f+s)` across translations. It therefore needs at most `s_p`
correlation-map updates, independent of the size of `X` and of all past
transfers. A single vertex transfer similarly costs at most `s_q` such updates.
Every step restores the same fixed representation schema; no product of past
basis matrices or deferred conversion list is retained.

If four existing background edges form a specified removable face boundary,
take the opposite signed transfer to move that part into `a`; the same applies
to a vertex coboundary and `b`. Each transfer can reduce current background
support without altering queries. It can also increase support if chosen badly.
Finding a beneficial transfer and amortizing a sequence of such choices are
separate algorithmic tasks. Equations (7)--(8) are exact online constructors,
not a claim that arbitrary dense basis changes cost their rank.

Opposite-factor general updates do not require global elimination to recover
compatibility: they alter two entries of `p` or `q` and the charged background
correlations. Their additional query work is determined by current coefficient
support. This avoids recomputing a phase-specific dense basis, at the price of
the explicit defect representation.

## 6. Exact redundancy needed for one-cell updates

Rank alone measures how many independent observations exist. It does not
measure how many distinct update directions must be reachable from one
physical representation with a specified number of changed cells.

### 6.1 General projective-direction theorem

Let `V` be a finite-dimensional vector space over `F_Q`, and let nonzero
vectors `g_1,...,g_M` span `V`, with pairwise distinct one-dimensional spans.
All states in `V` are possible and the query family distinguishes any two
states. For every `i` and every nonzero `delta in F_Q`, an update
`z <- z+delta*g_i` is allowed.

Use `m` fixed cells, each with exactly `Q` possible values. Count all
value-dependent persistent information: indices, tags, alternate buffers,
external counters, retained transcripts and any other state available to later
queries. There is no free current-value copy, free history or outside clock
encoding the operation. Computation and reads during an update may be
unrestricted; write addresses may depend on the state. Multiple physical
representations of the same logical state and nonlinear decoding are allowed.

**Theorem 1.** If every update changes at most one cell, then `m>=M`. This
bound is attained by an exact representation, without a query-cost guarantee.

**Proof.** Fix any reachable physical representation of `z`. Distinct pairs
`(i,delta)` produce distinct nonzero increments because the `g_i` have distinct
projective directions. Therefore there are exactly `M(Q-1)` distinguishable
logical successors. At most `m(Q-1)` other physical states are reachable from
the fixed representation by modifying one cell. Each physical state has one
correct logical interpretation; allowing many representations of one logical
state cannot increase the number of distinguishable successors. Hence
`m(Q-1)>=M(Q-1)` and `m>=M`.

For attainment, store one coefficient `a_i` for each generator and interpret
`z=sum_i a_i*g_i`. Initialization decomposes the desired state using any
spanning subset, charging its computation. Update `(i,delta)` changes only
`a_i`. Queries reconstruct the required linear combination or other requested
function of `z`; their potentially large computation and probes remain charged.
No event history is retained. Thus the exact minimum is `m_min=M` in this
one-write, `F_Q`-cell model, even when `dim(V)` is much smaller. QED.

The lower-bound proof is an elementary Hamming-neighborhood counting argument,
not a new general lower-bound technique. Its usefulness here is the matching
constructor and precise separation of rank from local reachability. If at most
`t` cells can change, the same argument yields the necessary condition

```
M(Q-1) <= sum_(j=1..min(t,m)) binom(m,j) (Q-1)^j.      (9)
```

Equation (9) is not asserted sufficient for `t>1`. Wider machine words, packed
fields, variable-length encodings, approximate answers, or free value-dependent
addresses change the model and must not inherit the `m>=M` conclusion unchanged.

### 6.2 Application to the connected frame

For one potential array, semantic states are
`V=F_Q^N/span{1}`, since all native edge differences are observable and the grid
is connected. The `N` vectors `[e_i]` span `V` and have distinct projective
directions when `N>=3`: if `delta*e_i-epsilon*e_j=c*1` with `i!=j`, a coordinate
outside `{i,j}` forces `c=0`, then `delta=epsilon=0`. Thus Theorem 1 proves that
**N field cells are necessary and sufficient for one-cell support of every
nonzero single-potential update**, although information dimension is only
`N-1`. For both independently observable factors there are `2N` distinct
directions in `V x V`, so `2N` cells are necessary and sufficient, versus
information dimension `2N-2`.

The background is frozen for this lower-bound phase and may be known. The
`2N` arrays in (3) meet the bound for varying state; fixed backgrounds and
coefficients have their separately charged storage/preprocessing. The theorem
does not erase that ledger. It also does not assert optimality for multiple
writes, packed words, or a query family that omits some original edge values.

The two unobservable scalar constants are therefore not merely accidental
historical debris in this model. Erasing them while preserving every one-write
update is impossible, even with nonlinear or noncanonical encoding. By
contrast, an event list of unbounded length is unnecessary: the matching
representation has fixed size and combines repeated/cancelled updates.

### 6.3 Why a failed minimal basis is informative, not fatal

Choose a reference face and materialize every other potential relative to it.
This uses the information-minimal `N-1` symbols, but changing the omitted
reference face changes all `N-1` represented coordinates. That is a failure of
this particular basis, not a general `N-1`-write lower bound.

Another information-minimal basis stores the `N-1` consecutive differences
along a path ordering all sites. Each original potential update touches at
most two difference cells. Recovering an original grid-edge difference then
requires summing along the path segment between its endpoints. For the explicit
row-major ordering, the wrap edge between the first and last rows at the same
column spans `N-L` path edges, so some native queries are long. This is a scoped
representation tradeoff; no universal long-query theorem is inferred from it.

What remains open is a sharp joint tradeoff among redundancy, update writes and
native query support for this connected family. A useful next discriminator is
a nontrivial small-redundancy encoding with bounded supports on both operations,
or a genuine model-wide obstruction. The one-write endpoint is now exact.

## 7. Failures and boundaries retained explicitly

1. **Dropping every invariant is wrong.** `p=q=0` does not imply `c_s=0`.
   Over `F_5` with `L=3`, take both backgrounds equal to one on every horizontal
   edge and zero on vertical edges. Then `p=q=0`, but every `c_s=9=4 mod 5`.
   The topological/background pairing remains observable. This is why the
   representation retains `c`, instead of replacing it by the local defects.
2. **The fast domain is not all native edge deltas.** A single edge delta is
   generally neither a face boundary nor a vertex coboundary. It goes through
   the exact fallback; omitting it would change semantics.
3. **Sparse initial defects do not imply sparse future defects.** The fallback
   support can become dense. No amortized sparse-background promise is claimed.
4. **A supplied local transfer is not a fast discovery algorithm.** The
   transfer identities prove correctness and a charged cost, not that one can
   find a globally optimal sequence without inspecting its input.
5. **A finite field is not a floating-point model.** Exact cancellation and
   neighbor counting use exact arithmetic. Numerical stability needs a separate
   analysis; the Rust witness uses modular arithmetic only.
6. **No unbounded topology changes are hidden.** The construction is a family
   for every fixed `L`; changing `L`, edge identities, boundary conditions or the
   observation family requires a separate transformation and cost proof.
7. **No engine maturity claim.** Scalar state operations have no destructor,
   borrowed-payload, crash-recovery or concurrent observer proof. Their absence
   limits the present claim and does not refute the algebraic construction.

## 8. Frozen validation plan and next tasks

The new safe Rust module uses no unsafe code, external crates, randomness,
threads or timing. Its bounded tests will compare formula (4) against a direct
sum over all original edge values for every translation, after generator
updates, both general fallbacks, zero cancellations and frame transfers. It
will also enumerate small quotient neighbors independently of the constructor
and retain the explicit `p=q=0`, nonzero-`c` counterexample. Field samples are
`F_2,F_3,F_5,F_7`; side lengths are stated in each test. These are new bounded
checks, not a rerun of the old 228-case matrix and not a substitute for the
parameterized proofs.

Do not execute a check before the root's source-freeze commit is pushed. Record
exact Rust 1.100.0/Edition 2024 command, source identity and result at the next
checkpoint. A test failure must retain the counterexample and lead to a proof
or implementation correction, not a weakened oracle.

Next research questions:

- Can sparse defect support be maintained or discovered online using work
  proportional to a strictly stated current-state invariant, with a matching
  obstruction for unavoidable global absorption?
- Can the two redundant field coordinates be traded for two-write updates
  without losing uniformly local original-coordinate queries?
- Which larger chain-preserving observation families still have sparse query
  templates, and which locality barriers follow from their update directions?
- Can a changing constraint graph admit local, semantics-preserving frame
  transitions without accumulating a long product of coordinate transforms?
- Can stable native metadata acquire such a conserved algebraic structure
  without restricting the actual store's public operations?

This is an active continuation checkpoint. A local construction, source freeze,
finite test completion or session boundary does not conclude the research.
