# Independent mathematical review: constructive extensions

Date: 2026-11-29. Reviewer: this investigation's graphic-proof reviewer,
separate from the document's author. No other concurrent research candidates
were read. This is an internal independent mathematical review, not an
external journal review, Lean formalization, or performance experiment.

Reviewed document SHA256:
`37bf8647597c163b8b8e7e2de542dae8a330d6b8f452d9a60dbabf81d19eb3a1`.
Reviewed source-record SHA256:
`0d8407edb864a5f643d55b07d83b9395a967b8a3cf5a5de7423c56da9888abed`.

## Disposition

**Accepted for the self-contained restricted deductions and exact examples.**
The local theorems do not depend on accepting the complete 2026 NC manuscript.
No new program, exhaustive search, benchmark or solver was executed for this
review. The final source includes the clarified odd-k domain, the balance
qualification on the dimension objective, the p-pair optimality certificate,
and the representation-specific incidence-projection obstruction.

## Checks and reasoning

### Bilinear cancellation and largest compatible partner

For A_l of size n-by-m, B of size n-by-r and C of size m-by-s, B^T A_l C is
r-by-s. The mixed term is a^T(B^T A_l C)b. Coefficient unit vectors prove
entrywise necessity, and a zero matrix proves sufficiency over any field.
The stacked matrix Q_U has Hr rows and m columns, so its kernel is exactly
the largest compatible right-update subspace and has dimension m-rank(Q_U).
These are dimensionally correct necessary-and-sufficient statements, not
sampled cancellations. Bases need not be sparse; their conversion and
membership work are correctly charged separately.

### The overlapping GF(2) family

Both forms I_2 and the coordinate swap send (1,1) to itself, whose dot
product with (1,1) is zero in GF(2). Thus the simultaneous mixed terms vanish.
Direct expansion gives identical changes to h1,h2 and an invariant
z2=h1+h2=(x1+x2)(y1+y2). The transform is invertible; no nonzero invariant
information is discarded. The claimed saving of one auxiliary write comes
with the explicitly stated two-summary read for h2 and all raw updates.
XOR/AND word operations are correctly described as 64 scalar identities,
not as field operations on a u64 field.

For p independent pairs, the stated spaces have dimensions p and p. The
sum of their diagonal pair matrices is I_(2p), so any universally compatible
spaces are orthogonal under at least that form and have dimension sum at
most 2p. The d=1 rank witness supplies the same bound within the document's
general certificate framework. Thus both sides are nontrivial and attain
the sum-dimension optimum; sparse basis existence is explicit in this family.

### Shrunk subspaces and paired certificates

For V in F^m, A(V) lies in F^n. Its perpendicular has dimension
n-dim A(V), yielding n+max_V(dim V-dim A(V)) exactly. The square-case
noncommutative-rank formula uses the explicitly stated shrunk-subspace
definition, rather than silently equating ordinary maximum matrix rank with
noncommutative rank. The document also correctly notes that maximizing the
sum alone permits a zero space on one side and does not imply balance or
locality.

The tensor certificate is sound over the declared field: for any V', the
nd-by-nd matrix Z maps V' tensor F^d into A(V') tensor F^d. Rank-nullity
bounds its rank by (n-dim V'+dim A(V'))d. A concrete minor or exact rank
witness of rank at least (n-c)d therefore bounds every shrinkage by c.
The exhibited V supplies the matching lower certificate. No existence of a
small blow-up over every field is assumed; supplied witnesses and algorithms
for finding them are kept separate.

The original ITCS 2017 paper was reopened independently. Its abstract and
Section 1.1 explicitly use this shrunk-subspace definition; Section 1.3
addresses blow-up certification. Its field-size hypotheses for algorithms
must not be erased when implementing a future search. The local supplied-
witness proof above needs no such algorithmic existence premise.

### Full matrix product

If every u v vanishes, all columns of every v lie in the orthogonal complement
of the span R of all rows of all u. Hence dim U<=Nr and dim V<=N(D-r).
Taking all permitted row and column spaces attains ND. This is a universal
subspace-product statement; no extension to arbitrary individual update
pairs or generic engine costs is justified or asserted.

### Incidence elimination and projection boundary

At k=3 each datum appears in three incidence and three complementary sets,
so the original seven hints contain one exact redundant coordinate. The
six-incidence transformation and its inverse are valid, and the recovery
coefficient is one at Johnson distance zero or two. Counts H:7->6,
fanout:4->3, and value-word query reads:13->12 follow exactly. Raw data writes
remain charged. The odd-k generalization is explicitly limited to k>=3,
preserving the original d<k condition.

The original Blasiak–Kleinberg–Lubetzky PDF was reopened independently. The
proof of Theorem 4.1 on printed page 23 explicitly factors the binary
intersection matrix through set incidence vectors; the report correctly
credits this prior-art mechanism rather than claiming a new code.

The stronger projection obstruction is also sound. Neighbor equations for a
fixed triple force its six hint coefficients to be constant on the triple
and on its complement; target/neighbor parities then uniquely give q=1_S.
The twenty triple incidence vectors span six dimensions. If only Pz is
stored, every feasible lifted coefficient lies in row(P), so preserving all
queries requires rank(P)>=6, even with every allowed raw cell available.
This rejects the family of rank-five projections of these incidence hints.
It does **not** reject unrelated five-hint row spaces, nor follow merely from
counting six independent original hints. This scope distinction is explicit.

## Remaining limits

The reported inspection of the complete recent NC construction has not been
independently replayed by this reviewer. Its local application is a prospective
search mechanism, and no accepted local theorem relies on its full proof.
The algebraic constructions remove exact dependencies in their declared
summary/update families. They do not yet identify a production subsystem,
prove coherent publication, or establish a hardware advantage. These are
separate next questions, not reasons to discard the mathematical results.
