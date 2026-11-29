# Exact adaptive action leaves and the finite minimax problem

Date: 2026-11-29, Asia/Shanghai. #24 continuation.
Status: independently reviewed proof-only extension. See
[`ADAPTIVE-LEAF-REVIEW.md`](../review/ADAPTIVE-LEAF-REVIEW.md) for the
separate derivation, scope check and strict example. No new runtime,
benchmark, finite search, or proof-kernel execution is claimed.

`TRANSITIONS.md` gives the exact fixed-replacement-footprint criterion and
explicitly leaves value-dependent write sets outside its global optimum.
Here that remaining model distinction is characterized exactly by what a
single adaptive decision leaf still cannot distinguish. The resulting
finite optimization is not asserted to be an efficient planner.

## 1. Model and costs

Work over a finite field F_Q. The logical state is x=r+Up and its retained
residual summary is s=Cr. U and C are fixed public matrices. For this
operation, all of p and s are supplied and conditioned on; their storage
counts, but their reads are excluded from the isolated cost below. There is
no other value-dependent source. The requested action is x<-(I_n+L)x.

A deterministic exact algorithm may adaptively read original residual
coordinates r_i. It then performs assignments to a chosen actual footprint
J, changes p to p+b, and must restore the exact residual summary s'=Cr'.
Coordinates outside J remain unchanged. At the leaf, the replacement
values a, control increment b and new summary are functions of the observed
transcript. They cannot depend on still unobserved residual values.

The modeled cost is the sum of nonnegative costs w_i for the distinct raw
coordinates read, plus nonnegative costs v_j for the final assignment stores
performed at coordinates in J. A store is charged even if its value happens
to equal the old value. If the algorithm can prove a slot can be left
untouched, it may omit that slot from J.

Control/cache writes, old-summary/control reads, arithmetic, table storage,
address calculations, branch behavior, transient storage and plan discovery
are not hidden engine costs: they are separately charged and outside this
two-component optimization. This is a sequential, staged operation model;
it gives no concurrent visibility, intermediate durability or panic protocol.

In the sequential model with unlimited ephemeral computation and no observer
of intermediate stores, an ordinary deterministic protocol can postpone its
writes without increasing these modeled costs. Simulate each intermediate
store in transient state; a later read of that overwritten value is already
known, while an untouched source still supplies its original value. Keep
only final assignments. Nonnegative costs make their total no greater than
the original stores. This normalization does not cover uncharged hardware
read-modify-write primitives, bounded transient storage, concurrency or
crash-visible intermediate state; those require separate models.

The fixed theorem's zero-path argument cannot impose one global column
condition on a value-dependent J: each leaf may only need to implement an
action on its own affine input fiber. The next theorem gives the correct
substitute.

## 2. An exact criterion for one adaptive leaf

Fix p, the actual supplied s, and a consistent raw transcript on a set I.
All original residuals consistent with that transcript form an affine space

    A=r0+K,      K=ker([C;R_I]).                         (1)

Here R_I selects the probed coordinates; r0 is any one consistent residual.
All inputs in A reach the same leaf, because they give the same answers to
all observations on that path. Let E_J contain the coordinate vectors in
J, and P_J=E_J E_J^T. The final raw vector is

    r'=(I_n-P_J)r+E_J a,
    p'=p+b.                                             (2)

**Theorem 1 (adaptive leaf completion).** A fixed J can complete this leaf
for every r in A if and only if

    (L+P_J)K=0,                                         (3)
    C P_J K=0,                                          (4)
    d0=(L+P_J)r0+LU p belongs to col([U,E_J]).            (5)

The zero action on a subspace means every vector in that subspace is
annihilated. Conditions (3)-(5) are independent of the chosen representative
r0, once (3) holds. The decoder may be nonlinear; a linear image solver at
the leaf suffices whenever these conditions hold.

**Necessity.** Inputs r and r+v with v in K have identical observations, so
the leaf uses the same a,b and s'. Their physically decoded successors
differ by (I_n-P_J)v. Their required successors differ by (I_n+L)v. Equality
requires (3). Their residual summaries differ by C(I_n-P_J)v. Since Cv=0,
requiring the same exact s' gives (4). For the representative r0, substituting
(2) into the desired output gives E_J a+U b=d0, proving (5).

**Sufficiency.** Solve E_J a+U b=d0 using (5). Set

    s'=s-C P_J r0+C E_J a.                              (6)

For r=r0+v, condition (3) makes the required vector
(L+P_J)r+LU p equal d0, so (2) produces exactly (I_n+L)(r+Up).
Condition (4) makes C P_J r=C P_J r0, so (6) is exactly Cr'.
The same assignments and metadata therefore work for every input at the
leaf. This proves all three conditions are sufficient.

No unobserved value is supplied by choosing r0: it is an algebraically
computed representative of the known affine fiber. Any representative
gives the same d0 and needed C P_J r0. Constructing it and solving the image
equation may be expensive; their cost is not a free implementation oracle.

### 2.1 Relation to the fixed-support theorem

When the same I,J must serve all r, the affine fibers range over all possible
observations. Requiring center feasibility (5) on every fiber is equivalent
to the earlier global image condition col(L) subset col([U,E_J]), together
with its row constraints. At one actual leaf, however, only its particular
d0 must lie in that image. Replacing (5) by the global condition can reject
a valid adaptive branch.

For fixed I,J, (3) is equivalent to row(L+P_J) subset row([C;R_I]); (4)
is equivalent to row(C P_J) subset the same row space. The adaptive result
therefore preserves the blind-assignment and future-cache-repair obligations
exactly. It does not discard them when the write set changes by input.

## 3. Exact finite minimax recurrence

For a nonempty affine fiber A=r0+K with C constant on A and fixed p, let

    Stop(A;p)=min_(J satisfying (3)-(5)) sum_(j in J) v_j,  (7)

with minimum of the empty set equal to infinity. This allows arbitrary
exact leaf assignments and free control/cache work within the declared cost
model. Define the informative coordinates

    Info(A)={i : there is v in K with v_i != 0}.          (8)

A coordinate outside Info(A) is already determined by the observations.
Reading it cannot refine the input fiber, so nonnegative-cost raw reads of
such coordinates are unnecessary. In particular, already-read coordinates
are excluded. This prevents a circular recurrence on an unchanged fiber.

**Theorem 2 (finite exact decision optimization).** The optimum worst-case
additional modeled cost for the fiber is

    Opt(A;p)=min(
      Stop(A;p),
      min_(i in Info(A)) [w_i +
        max_(alpha in F_Q) Opt(A intersect {r_i=alpha};p)]
    ).                                                  (9)

Every child fiber in (9) is nonempty and has dimension dim(K)-1, since a
nonzero linear coordinate functional on K maps onto F_Q. Thus the recurrence
is acyclic by affine dimension and determines a finite optimum. Reaching a
singleton and replacing all raw coordinates always supplies a finite leaf;
it can set b=0, compute the desired output, and rebuild s'.

**Proof.** A staged exact strategy either stops and executes some feasible
leaf, costing at least (7), or first reads an informative coordinate i. The
worst-case next input value leads to its most expensive child fiber, giving
the lower direction of (9). Conversely, choose a minimizing stopping action
or probe and recursively choose an optimal child strategy. The finite
dimension decrease proves this constructs a valid finite decision tree with
the stated cost. The choices are finite: at each node there are at most n
informative probes and 2^n candidate write subsets, over a finite set of
affine fibers. No complexity advantage follows from their finiteness.

For the original operation with free supplied p,s, the optimal overall
worst-case cost is the maximum of Opt({r:Cr=s};p) over the allowed p and
consistent s. Conditioning on a narrower reachable state family changes the
optimization and must be stated. The proof above assumes the complete
affine fibers, not an uncharged promise about their unknown elements.

This is an exact specification/search recurrence, not a practical online
solver. Enumerating affine states, write subsets and leaf image solutions
can be exponentially expensive. Old-summary/control access, sparse plan
representation and computation are all necessary before an implementation
could use any certificate derived from (9).

## 4. A strict adaptive improvement on the full input space

Here is a small exact separation with no supplied summary and no controls.
Let F=GF(2), n=3, U=C=0, and let

    Lx=(x1+x2, x1, x2),
    F x=(I_3+L)x=(x2, x1+x2, x2+x3).                     (10)

F is invertible: its first output reveals x2, its second then reveals x1,
and its third then reveals x3. Give every raw read and raw store unit cost.

**Proposition 3.** Every fixed-replacement-footprint strategy costs six in
the worst case, while the optimum adaptive strategy costs exactly five.

**Fixed lower bound.** The image of L includes (1,1,0) and (1,0,1), so its
coordinate support covers all three positions. With U=0, the fixed-support
column condition forces J={1,2,3}. Then L+P_J=F has full rank, forcing all
three original raw reads. Three reads plus three stores cost six. Reading
everything and storing the full result attains this.

**Adaptive construction.** Read x1 and x2 first. If x2=1, also read x3.
Write precisely the nonzero coordinates of the delta Lx, using their known
old values. The four symbolic cases are:

| x1 | x2 | Delta support | Raw reads | Stores | Cost |
| --- | --- | --- | ---: | ---: | ---: |
| 0 | 0 | empty | 2 | 0 | 2 |
| 1 | 0 | {1,2} | 2 | 2 | 4 |
| 0 | 1 | {1,3} | 3 | 2 | 5 |
| 1 | 1 | {2,3} | 3 | 2 | 5 |

The table is a direct symbolic proof, not a reported executable experiment.

**Adaptive lower bound.** Every leaf must read x1: if e1 remains in K,
(L+P_J)e1 is either (1,1,0) or (0,1,0), never zero. Likewise every leaf
must read x2, since (L+P_J)e2 is either (1,0,1) or (1,1,1). On inputs
with x2=1, coordinate three must change, so 3 belongs to the actual J.
If x3 were unread, e3 would remain in K and
(L+P_J)e3=e3, violating the leaf criterion. Those inputs therefore require
three reads. Their delta has exactly two nonzero coordinates, so with no
control image at least two raw stores are also necessary. The worst-case
cost is at least five, attained by the construction.

This result is a separation inside the stated raw-read/actual-store model.
It does not assert a five-operation CPU implementation, because branching,
arithmetic and address selection have not been charged in those units.

## 5. Provenance and unresolved practical work

The indistinguishability and row-space machinery is inherited from C19's
systematic data-structure results and the exact assignment/cache theorem
in `TRANSITIONS.md`. Optimizing an adaptive decision tree by its next probe
and worst child is a standard finite dynamic-programming principle. This
document's contribution is the explicit correct leaf target for anchored
state with future-cache repair, its center-feasibility condition, and the
resulting scoped separation. No literature-priority certification is made.

The next useful question is whether specific action/summary geometries admit
small, reusable certificates or direct policies for (9), with charged
planning and hardware support. The finite recurrence itself does not solve
that algorithmic problem or remove the hard fixed-support supplementation
subproblems already identified in the parent work.
