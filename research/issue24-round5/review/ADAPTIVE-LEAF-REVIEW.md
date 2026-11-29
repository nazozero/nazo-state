# Independent review of adaptive action leaves and finite minimax cost

Date: 2026-11-29, Asia/Shanghai. Root proposed the affine-leaf criterion;
this reviewer independently derived its necessity and sufficiency and the
strict three-bit separation below. This is proof-only review, with no new
benchmark, finite execution or formal proof-kernel claim.

## 1. Model that the characterization actually covers

Retain the fixed additive chart `x=r+Up` and explicit summary `s=Cr` over
a finite field. One fixed operation requests `x'=(I+L)x`. The current
descriptor `p` and summary `s` are already supplied. An algorithm may
adaptively read original raw coordinates, then choose raw cells to assign,
descriptor changes and the repaired summary. All computation on the
observations is unrestricted in the mathematical source-access model.

A leaf has an observed raw read set `I` and one nonempty residual fiber

    A = r0+K,       K=ker([C;E_I^T]).

The values read, supplied summary and supplied descriptor are fixed at this
leaf. Its chosen actual raw assignment footprint is `J`; its assigned
values `a`, descriptor increment `b` and new summary are therefore constants
over `A`. The successor has

    r'=(I-P_J)r+E_J a,      p'=p+b,      s'=Cr'.

The cost is charged raw probes and actual raw store instructions, with
fixed nonnegative cell weights. This is not unobserved Hamming distance
between old and new values. A blind store that happens to write an equal
value still has its store cost. Cache/control reads and writes, arithmetic,
public matrices, addresses, branch tests and planning are separate charges.

## 2. Exact leaf criterion

Put `W=[U,E_J]` and

    d0=L(r0+Up)+P_J r0.

**Reviewed proposition.** An exact leaf completion exists if and only if

    (L+P_J)K=0,                                    (1)
    CP_J K=0,                                      (2)
    d0 belongs to col(W).                          (3)

Unlike the old fixed-support theorem, (3) is a condition on one known
fiber representative, not the global inclusion `col(L) subset col(W)`.
The latter would incorrectly restrict an adaptive writer's leaf.

**Necessity.** For two inputs differing by `k in K`, the final logical
difference is `(I-P_J)k`, because all assigned values and the descriptor
are equal. Correctness requires `(I+L)k`; hence (1). The final summary
must also be equal, so `C(I-P_J)k=0`. Since `Ck=0`, this is (2). At the
representative input, the exact logical displacement equation is
`Ub+E_Ja=L(r0+Up)+P_Jr0`, giving (3).

**Sufficiency.** Choose any `b,a` solving `W[b;a]=d0`, assign them as
above, and set `s'=C((I-P_J)r0+E_Ja)`. Equality at `r0` is exactly (3).
Condition (1) extends logical equality to every `r0+k`; condition (2)
makes the new summary independent of `k`. Thus the same completion works
on the whole fiber.

Changing representative to `r0+k` changes `d0` by `(L+P_J)k=0`, so the
criterion and feasible assignments do not depend on that choice. It also
handles empty `J`, noninjective `U`, singular logical actions, blind erasure,
and public caches with redundant rows. No inverse of the action is needed.

## 3. Exact finite decision recursion, with its limits

Let `Stop(A)` be the minimum sum of store weights over every `J` satisfying
(1)-(3), or infinity if no such `J` exists. For a state consisting of its
nonempty fiber `A`, previously read coordinates `I` and supplied `p`, define

    Opt(A,I) = min(
       Stop(A),
       min_(i not in I) [ w_i + max_(v: A_iv nonempty)
                                      Opt(A_iv,I union {i}) ] ),

where `A_iv={r in A:r_i=v}`. This recursion is exact for the stated
deterministic decision-tree model. An optimal protocol either stops with
a feasible leaf or reads an as-yet unread coordinate; the adversary selects
a nonempty value fiber. Conversely every minimizing choice constructs a
legal tree. Depth is bounded by `n-|I|`; zero-cost reads cannot create an
infinite recursion because the read set increases. Full raw information
always permits direct materialization, so the finite optimum is attained.

Each fixed supplied summary value is one initial fiber. A worst-case
bound over the full initial-state set takes the maximum over admissible
initial summaries and descriptors; a bound for one fiber is not silently
that global value. Acquiring the supplied `p,s` is not priced by this
conditional recursion. A model with optional paid cache reads is a larger
problem.

The recurrence is ordinary minimax/Bellman decision-tree reasoning, not a
new polynomial-time algorithm. Its accepted novelty scope is the exact
stopping predicate for action completion with unread raw state and a
mandatory future cache, together with resulting model-specific separations.
Enumerating fibers and footprints can be exponential. It gives no hardware
speedup or large-engine planning guarantee.

### Why reads-first leaves are a defensible normal form

For one sequential operation with arbitrary ephemeral computation, no
observer of intermediate state, and nonnegative per-access costs, an
ordinary deterministic protocol can postpone intermediate stores. Simulate
their known values in ephemeral state. A later read of an overwritten cell
is then already known; reading an untouched source coordinate supplies the
same original value. Retain only each final assignment, and omit final
stores known to be unnecessary. This does not increase modeled original
source-probe or store cost.

This normalization is not a concurrency, crash or publication theorem. It
does not apply to a model granting an uncharged hardware read-modify-write
oracle, to an operation that must expose intermediate stores, or to bounded
ephemeral computation without separately accounting for that bound. Those
would require their own model.

## 4. A strict adaptive advantage with no precomputed cache

Over GF(2), set `n=3`, `U=C=0` and unit raw read/store costs. Request

    Lx = (x1+x2, x1, x2),
    (I+L)x = (x2, x1+x2, x2+x3).                   (4)

The latter map `F=I+L` is invertible. The image of `L` is the
two-dimensional even-parity subspace: every nonzero displacement has two
nonzero coordinates, but their union is all three coordinates.

**Fixed actual supports cost exactly six.** A fixed assignment footprint
must contain `col(L)` in its coordinate span and therefore must include
all three coordinates. For `J={1,2,3}`, the completion target `L+P_J=F`
has full row rank, requiring all three raw input reads. Three reads and
three stores attain six.

**Adaptive worst-case cost is exactly five.** First read `x1,x2`. If
`x2=0`, the displacement is either zero or `(1,1,0)`, so at most two
already-read cells are stored, for total cost at most four. If `x2=1`,
read `x3`; the displacement is either `(1,0,1)` or `(0,1,1)`, so store
exactly its two nonzero positions, for total cost five. All stores use
known original values to produce their new values.

For necessity, if original coordinate `i` was unread on a leaf, flipping
it must change the final output by either `e_i` (when it is untouched) or
zero (when it is blindly assigned). Yet `Fe1=e2` and `Fe2=(1,1,1)`.
Consequently coordinates 1 and 2 must be read on every leaf. On any input
with `x2=1`, the third output differs from its old value, requiring a store
to coordinate 3. Because `Fe3=e3`, that coordinate cannot be blindly
assigned while still unread: flipping its hidden old value changes the
required answer. Thus the third coordinate must be read too. Such inputs
have exactly two changed raw values and, with no control space, require at
least two stores. The lower bound is three reads plus two stores, or five.

The example proves a genuine strict adaptive separation without treating
all raw values as free cached observations. It does not establish a growing
asymptotic separation or prove that its finite planner is practical.

## 5. Counterexamples and accounting that remain essential

Blind clearing of a coordinate can require no old-value read; replacing
`L+P_J` by `L` would again reject it. Partial blind erasure can nevertheless
require an old read to repair a cached sum, so condition (2) cannot be
dropped. If a proposed leaf writes a permitted superset but leaves some
cells unchanged, use its **actual** assignment subset in (1)-(3).

State-dependent selection of the assigned values, footprint or cache
outputs based on an unread source is not available for free. The leaf
conditions apply to all states in the complete indistinguishable fiber,
not just to the one concrete execution seen during a test. Finally, one
GF(2) coordinate is a mathematical bit cell here; hardware words, address
dependencies and cache-line traffic require an explicit different charge
model rather than multiplying these counts into fabricated cycle estimates.
