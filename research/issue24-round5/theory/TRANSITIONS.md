# Two-sided action support and exact future-summary repair

Date: 2026-11-29, Asia/Shanghai. #24 continuation.
Status: proof draft submitted for independent review. No execution claimed.

This document joins four costs that should not be optimized independently:
information read, physical coordinates rewritten, control coordinates
changed, and future summaries repaired. It uses the anchored representation
from `BOUNDED-ACTIONS.md`:

    x=r+Up,       s=Cr.

U and C are fixed public matrices. U need not be full column rank for this
document, although removing its kernel is sensible preprocessing. We count
all control and cache storage. There is no external history or hidden source.

## 1. Exact action execution with assignments as well as increments

Let x<-(I+L)x be a fixed linear action. Fix a set I of residual coordinates
the algorithm may read and the set J replaced by computed assignments on
every execution. J is the chosen replacement footprint, not just an allowed
write superset. Let E_J be the matrix
whose columns are the coordinate vectors in J, let R_I=E_I^T select reads,
and let P_J=E_J E_J^T be the diagonal projection onto J. I and J are fixed
independently of the values in r,p.

The available observations are all of p, s=Cr and r_I. Reading p and s,
coefficient lookup and arithmetic have separate costs. Residual coordinates
outside J remain byte-for-byte unchanged. The successor must have the form

    r'=(I_n-P_J)r+E_J a,
    p'=p+b,
    s'=Cr',                                      (1)

where a,b and s' are computed exactly from the available observations.
The algorithm and decoder may be nonlinear. Blind assignment to a raw slot
is allowed; it need not first read that slot. If a slot is left unchanged
without reading it, omit it from J. For a fixed allowed-write superset, a
protocol can choose a replacement subset and apply the theorem to that subset.

Define H_I=[C;R_I] and

    D_J = [ L+P_J ; C P_J ].                     (2)

**Theorem 1 (exact fixed-support replacement criterion).** A protocol of
the stated form exists for all r,p if and only if

    col(L) subset col([U,E_J]),                  (3)
    row(L+P_J) subset row(H_I),                  (4)
    row(CP_J) subset row(H_I).                   (5)

Equivalently, (3) and row(D_J) subset row(H_I) hold.

**Necessity of (3).** Every physical action changes logical x by
U b+E_J(a-r_J). Therefore Lx belongs to col([U,E_J]) for every x. Setting
p=0 permits arbitrary x=r, proving (3).

**Necessity of (4).** Fix p, and compare residuals r and r+v where H_I v=0.
Both executions have identical observations and therefore identical a,b.
Their final decoded states differ by (I_n-P_J)v. Correct logical results
differ by (I_n+L)v. Hence (L+P_J)v=0, giving (4) by annihilators.

**Necessity of (5).** The same two executions must compute identical s'.
Their residuals differ by (I_n-P_J)v, so C(I_n-P_J)v=0. Because Cv=0,
this is CP_J v=0, proving (5). This obligation does not follow merely from
correctness of the current logical output: it preserves future behavior.

**Sufficiency.** From (4), compute (L+P_J)r using H_I r. The known p also
gives LU p. Their sum

    y=(L+P_J)r+LU p

lies in col([U,E_J]) by (3). Choose any fixed linear right solver on that
image and obtain a,b with E_J a+U b=y. Equation (1) then decodes to

    r-P_Jr+E_Ja+U(p+b)
      =r+Up+Lr+LU p=(I_n+L)x.

From (5), compute CP_Jr, and set

    s'=s-CP_Jr+C E_J a.                         (6)

This is exactly Cr'. Thus a linear protocol suffices whenever any exact
protocol with the fixed read/write sets can succeed.

No inverse of I_n+L is needed. The action may erase information. The theorem
does not assume disjointness of the control image and the overwritten raw
coordinate span; the right solver can choose any valid decomposition.

### 1.1 Why the tempting simpler condition is false

One might replace (4)-(5) by row(L) subset row(H_I), reasoning only about
the delta Lx. That rejects valid blind assignments. With U=0,C=0,I empty,
J={j}, and L=-e_j e_j^T, the action simply assigns r_j=0. It needs no raw
read, but row(L) is nonzero. The correct target L+P_J is zero.

Conversely, checking only (3)-(4) admits an invalid future cache. Let n=2,
U=0, C=(1,1), I empty, J={1}, and L=-e_1 e_1^T. Blindly clearing the first
slot gives the correct current logical vector. But the old summary r_1+r_2
does not determine the required new summary r_2. Inputs (0,0) and (1,-1)
have the same old summary and different new summaries. Here (3)-(4) hold
and (5) fails. A correct representation must read missing information,
retain a different summary, or change the output contract.

This counterexample is important for lazy state algorithms: a valid present
projection is not enough if its supporting cache cannot be repaired after
an information-erasing update.

### 1.2 The read-modify-write specialization

If J subset I, then the overwritten old coordinates are observed. Condition
(5) is automatic, and (4) is equivalent to row(L) subset row(H_I). In this
case a simultaneous factorization exists:

    L=[U,E_J] K [C;R_I].                        (7)

To see this, factor L through H_I using its row inclusion, then choose a
linear section into [U,E_J] using its column inclusion. Conversely (7)
implies both inclusions. This is the valid two-sided sparse-exception model
for explicitly computed additive deltas. It does not cover blind overwrite
unless the old values are actually read and charged.

## 2. The exact joint read/write optimization for a fixed write footprint

Give every raw coordinate a nonnegative read cost w_i. For a fixed J which
satisfies (3), Theorem 1 and the parent's exact supplementation argument give

    minimum worst-case new raw traffic
       = tau_w(C,D_J)
       = min_I {sum_(i in I)w_i:
                row(D_J) subset row(C)+span(e_i:i in I)}.    (8)

An adaptive algorithm cannot improve this optimum when its permitted write
set J is fixed. Run its zero-residual path at a fixed p. Any residual in the
kernel of its old summary and the probed coordinates follows that same
path; the two necessity arguments force the row inclusion for D_J. A fixed
probe set and the linear construction attain the optimum.

If an implementation charges a fixed nonnegative cost v_j for overwriting
each chosen raw coordinate j, then the exact modeled read-plus-write cost
of a fixed-support strategy, excluding control/cache writes and arithmetic,
is

    min_(J satisfying (3))
      [ sum_(j in J)v_j + tau_w(C,D_J) ].         (9)

Equation (9) is not claimed to have an efficient optimizer. The general
supplementation problem already contains classical syndrome decoding. A
useful algorithm needs tractable geometry or a supplied certificate. Old
summary reads, a/b computation, descriptor parsing, modified control cells,
cache writes, and physical cache-line effects must be charged in addition.

For fully adaptive write sets J(r,p), (9) is a bound on the fixed-support
subclass, not an exact optimum of every adaptive implementation. The
zero-path still gives the row necessity for its particular J, but does not
imply the global column condition for that one write set. A state-dependent
write cover is a separate research problem.

## 3. Changing coordinates within the same mathematical spaces

Suppose U'=U S and C'=T C, where S and T are invertible. This is a
representation-only basis change: every logical value x remains fixed.
The exact transition is

    r'=r,     p'=S^-1 p,     s'=T s,
    H'=T H S.                                    (10)

If H=A D and an invertible feedback basis change W is also desired, choose

    A'=T A W,    D'=W^-1 D S,    z'=W^-1 z.       (11)

Then H'=A'D' and z'=D'p'. Thus no raw array entry is rewritten or reread
merely because these bases change. Dense S,T,W still cost the work needed
to read and multiply their control/summary vectors. Sparse transforms can
cost less. Their descriptions and the changed query/update coefficients
are charged. There is one current basis, not a history of transforms.

Materializing the full new U' or C' matrices can itself require work that
grows with n, despite zero raw-value traffic. A bounded implicit descriptor
avoids that materialization only by charging its decoding or matrix
multiplication on later operations. Equation (10) is not a constant-time
claim for arbitrary basis input.

For the original action U B C, its coordinates become B'=S^-1 B T^-1.
Computing a full family of transformed B values can be expensive; keeping
a compact old descriptor with a bounded current map is legitimate only if
its subsequent decoding cost is charged.

This is precisely the zero-information-deficit case. It does not imply that
all basis transitions are free, nor that sparse supports survive arbitrary
S,T. A dense transform can turn one-summary-write native updates into d
summary writes and one-control-read queries into k reads. The construction
separates raw migration from the support quality of the new basis.

## 4. Outside the old action or observation spaces

If a proposed new action has an image not contained in col(U), leaving every
raw residual unchanged is impossible. Its missing image directions must be
added to the control space or carried by raw writes J satisfying (3).

If only the observation matrix changes to C', while U,p,r are retained,
then constructing s'=C'r has the exact raw rescue cost tau_w(C,C'). A rank
deficit of one can still require n raw reads: C=0 and C'=1^T. The low-rank
feedback formula does not remove this acquisition obligation.

If U and C change together, the needed cache after a residual rewrite
depends on that same rewrite. One must not optimize new-summary reads and
raw normalization independently and add their optima: reads may be shared,
and an overwrite can destroy information needed to repair the new summary.
Theorem 1 is an exact closed subproblem of that joint transition. General
value-dependent rebasing and dictionary growth remain open.

## 5. Scientific status and attribution

The row-space indistinguishability tool is inherited from C19
`BOUNDARIES-AND-PRIOR-ART.md`, where systematic linear data structures,
matrix rigidity and syndrome-decoding antecedents are identified. The
column-space constraint is elementary linear algebra. This continuation's
specific result is their exact conjunction with blind assignment and the
additional future-cache-repair target CP_J. It is presented as an explicitly
proved model-specific result, not as a certified literature-first theorem.

No independent proof checker or search has been executed for this document.
An independent reviewer must assess all three conditions, the blind-clear
counterexamples, and the limited adaptive-write claim before publication.
