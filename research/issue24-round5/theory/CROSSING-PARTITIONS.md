# Crossing partitions: a dense closed family and its failure boundaries

Date: 2026-11-29, Asia/Shanghai. #24 continuation. Proof/example draft,
submitted for independent review. Measurements, if any, belong to the
separate source-frozen executable evidence.

## 1. A fully dense family with genuinely interacting actions

Fix a,b,c positive integers. Logical coordinates are (j,h,t) with
0<=j<a, 0<=h<b, 0<=t<c, so n=abc. Their values are arbitrary elements of F;
there is no sparse-state assumption. A row has bc coordinates and a column
has ac. The interface includes arbitrary point increments, arbitrary point
assignments, raw point reads, column sums, and the compact action

    feed(j,h,alpha):
      every x_(j,k,t) += alpha * sum_(i,u) x_(i,h,u).       (1)

All right-hand sides refer to the pre-operation state. This is not a fixed
externally supplied row offset: the offset depends on the current dense
state, including previous feedback operations. It is also not enumeration
of bc separate mutations. The declared descriptor is (j,h,alpha).

Set U_(j,h,t),i=[j=i] and C_k,(j,h,t)=[k=h]. These are the row-indicator
and column-sum matrices. Their composition is

    H=C U=c * 1_(b by a).                                  (2)

The matrices U and C each have n nonzero entries, but every raw row of U
and every raw column of C has just one. If c is nonzero in F, H has rank
one, with A=c*1_b and D=1_a^T. Retain

    x_(j,h,t)=r_(j,h,t)+p_j,
    s_h=sum_(i,u) r_(i,h,u),
    z=sum_i p_i.                                          (3)

All r values may be nonzero and unrelated. Column h is exactly s_h+c z.

**Proposition 1 (closed constant-work operations).** Every operation in
the stated interface has constant scalar work after initialization:

* point increment delta: r_(j,h,t)+=delta; s_h+=delta;
* point read: r_(j,h,t)+p_j;
* point assignment v: read the current value, set
  delta=v-r_(j,h,t)-p_j, then use the point-increment rule;
* column h: s_h+c z;
* feed(j,h,alpha): compute delta=alpha(s_h+c z), then
  p_j+=delta and z+=delta.

**Proof.** The point rules preserve (3) directly. Adding delta to row j
adds delta to one p coordinate and adds c delta to every logical column,
exactly the effect represented by z+=delta. Therefore the feedback source
is current and all operations preserve the same invariant. Induction proves
every finite mixed history. Storage is n+a+b+1 field values, independent of
history and of the number of nonzero r values. Initial p=z=0; one pass over
the borrowed/moved input values builds s.

When c=0 in F, H=0. The source column is s_h and feedback never changes it.
The z coordinate can be omitted; all feedback actions then commute as the
square-zero case. The c!=0 case need not commute and can contain singular
actions. Both cases belong to the theorem, but a benchmark of only c=0
does not test the feedback correction term.

For a u64 XOR/AND executable witness, each bit is a separate GF(2) lane.
Odd c gives H=1 in every lane; even c gives H=0. This does not implement
GF(2^64), ordinary u64 addition, integer money balances, or TTL arithmetic.

## 2. Exactly which repeated maintenance is removed

A direct array keeps every x coordinate materialized. A feed must read
the requested column (unless separately cached), then modify every row
coordinate whose delta is nonzero. An improved ordinary row-lazy control
keeps r and p but materializes all current logical column sums q_h.
It answers a column in one read and a point in two. Every feed with
c*delta!=0 changes all b q_h cells, so that particular layout must perform
b summary writes. This is a physical-layout lower bound, not a universal
algorithm lower bound.

The factored state retains s and one additional derived scalar z instead.
A feed changes one p cell and z. Its source observation takes two scalar
reads, and a column query takes two, in exchange for removing the b-vector
rewrite. Arbitrary point mutations still touch one r cell and one s cell.
Both states use the same full raw values and row offsets; the comparison
does not exploit sparsity, ignore general point updates, or change the
logical feedback contract.

This interpretation is ordinary low-rank/factored maintenance at the
primitive level. The contribution being tested is the closed full-state
operation family with exact simultaneous support accounting, not a claim
that a common offset is a new mathematical object.

## 3. Dynamic representation is different from dynamic membership

A permutation or invertible change of the row/control basis preserves the
same image space. The transport theorem in `TRANSITIONS.md` updates p and
its current feedback coordinate without rewriting r. A dense new basis may
nevertheless increase per-query support. Merely changing basis does not
promise the same constant work profile.

Changing which records belong to which rows/columns changes H itself.
For arbitrary partitions, H_hj is the number of coordinates in the
intersection of column h and row j, interpreted in F. The relevant parameter
is rank H together with sparse supports of its factorization, not the
density of the data values.

A single membership insertion changes H by one rank-one matrix. Such
changes need not preserve low rank: over GF(2), starting from the all-ones
square matrix and adding one extra member in each diagonal intersection
produces H=J+I. For even a=b, H has full rank a, by the same elementary
argument used for the complement-action family in `BOUNDED-ACTIONS.md`.
Thus only a additional memberships can destroy the rank-one feedback
certificate. This example does not by itself destroy constant work: retain
z=sum p and use column h = s_h+z+p_h. It is exactly the decomposition
H=1*1^T+I from `BOUNDED-ACTIONS.md` Section 3.3. More general membership
edits may lose both low rank and small residual query support. The theorem
does not make arbitrary dynamic keys or changing membership constant-time.

The low-rank criterion has a real converse under the source-free feedback
contract: a full-rank H needs that many independent feedback values if raw
p is not accessed. Probe-assisted action decompositions can sometimes
escape, as the dense complement family demonstrates. Whether those can be
maintained cheaply under arbitrary membership edits is open.

## 4. Limitations relevant to native state storage

The construction is exact for field-valued metadata. It does not move or
clone unrelated payload objects. A possible engine use keeps nonnumeric
payloads under stable identities and applies this representation only to
numeric metadata whose bulk operation contract matches (1). Normalizing
the representation does not erase object ownership, destructor or borrowing
obligations.

A mutable global feedback coordinate z can be a contention point. The
sequential constant-work proof does not give a multicore win, linearizable
multiwriter protocol, a nonblocking reader lifetime scheme, or crash
recovery. A synchronization wrapper needs its own proof and measurement.

Expiry is not a field-valued linear query. If TTL predicates depend on a
transformed deadline, reading one deadline may remain cheap, while finding
all newly expired objects can require an index update or output enumeration.
Deleting or renewing arbitrary members can also change the intersection
matrix. No common-offset formula removes these obligations automatically.

Absolute assignment requires enough old information to repair cached sums.
The blind-overwrite/cache-repair counterexample in `TRANSITIONS.md` prevents
treating that step as free. Batch feedback likewise needs pre-state source
values when the API means simultaneous actions; sequential feedback has a
different mathematical result.

These limits define useful next research problems. They do not invalidate
the dense finite-state construction or justify forcing it into the engine.
