# Independent review: selector–capacity theorem

Reviewer: the independent certificate/checker subtask of Issue #26.
Reviewed `../SELECTOR_CAPACITY.md` and `../check_selector_capacity.py`.
This is an independent same-team mathematical/code review, not external peer
review, a worldwide novelty certificate, or proof-assistant verification.

## Verdict

The binary formula

```
S_min(m,c) = ceil((c+1)/(m-c+1))
```

is correct for the stated **arbitrary-universe, record-local home-decoding**
model. The upper construction supports arbitrary completed sequential updates
with at most one surviving exact identity moved. The general-H composition
cover reduction is also correct as a static/slow-reconstructive result. I found
no counterexample within those quantifiers.

## Lower bound: independently checked quantifiers

For fixed finite `m,S,H`, the complete residue signature has at most
`(H+1)^(m*S)` possibilities, including invalid cells. With
`U > (c-1)*(H+1)^(m*S)`, some signature contains at least c distinct residues.
This is a sufficient threshold depending on the proposed selector budget;
neither its tightness nor a bound for every smaller finite U follows.

Choose exactly one key from each of those c distinct residues. Every H-part
composition of c can be assigned as their home counts. At a fixed selector,
all chosen residues have identical permitted slot classes, so each count must
fit in its corresponding class. Invalid cells only remove capacity and cannot
weaken the bound. Arbitrary numeric dependence on residues is already captured
by the full signature. Opaque payloads cannot supply a distinguishing channel:
the stated decoder does not consult them, and the lower-bound instances may
choose equal payload values anyway.

The reduction remains necessary if the implementation restricts its reachable
family further: every promised logical state must still fit at some selector.
Unlimited movements or a longer history cannot create an additional local
decoding signature without an additional persistent selector state.

For H=2, one m-capacity vector covers at most `m-c+1` consecutive possible
home-zero counts. Covering c+1 counts therefore gives the claimed lower bound.
The constructed selector intervals partition all counts and have nonnegative
capacities: their last starting count is at most c, hence their last cutoff
is at most `c+(m-c)=m`.

**Necessary scope counterexample.** If the arbitrary-universe qualifier were
removed, the claimed formula would be false: the inherited and independently
certified K4 model has `m=c=4`, U=3, S=1 and one-move dynamic closure, whereas
the arbitrary-universe formula gives S=5. Similarly the new finite U=4
two-slice construction has S=2. Neither contradicts the homogeneous-signature
lower bound, because those finite universes need not contain the required
homogeneous c-subset.

## Dynamic upper bound: cutoff changes do not reinterpret survivors

Let `g=m-c`, `n0=j(g+1)+r`, `0<=r<=g`, and cutoff
`a0=j(g+1)+g`. For every legal count pair,

```
n0 <= a0 <= g+n0 <= m-n1.
```

Thus the cutoff is within the canonical empty gap or at its boundary. Home-zero
records occupy `[0,n0)`; home-one records occupy `[m-n1,m)`. The same inequality
applies **after** every update with the newly computed selector. Even when j
changes and the cutoff jumps by g+1, no surviving record crosses from one
decoded home to the other. This resolves the main potential identity risk.

Insertion into either run uses an empty inner-boundary cell because total
occupancy is below c. Deletion fills its hole with the same run's inner-boundary
record and clears that boundary. If the deleted record was already there, no
survivor moves; otherwise exactly one does. Both source and destination are
within the same decoded run in the new image. Equal residues in opposite homes
remain separate exact keys; unequal or equal opaque payloads do not affect the
argument. Replacement, missing removal and capacity failure need no physical
rearrangement.

Edge cases also satisfy the proof. At g=0, the selector is the exact home-zero
count and full images have no gap. At c<=m/2, S=1 and the fixed cutoff leaves
enough cells for either run. At c=1 there need not be any survivor movement,
although the theorem conservatively states the upper bound for d>=1.

Empty initialization chooses j=0. Rebuilding any legal logical image uses at
most c insertions and zero survivor relocations during those insertions, while
still paying the scans and selector changes. Completed-image recovery scans
and validates the physical runs plus selector and key uniqueness. The text
correctly excludes torn images, resize movements and concurrent observers.

## General-H construction and accounting qualification

A cover of all size-c H-compositions also covers lower occupancy: extend the
current count vector to total c, choose a dominating capacity vector, and use
the corresponding fixed slot partition. This works for arbitrary residue
values, including the same residue in different homes. At full capacity c=m,
coordinatewise domination forces equality, so one selector covers exactly one
composition and the stated binomial count follows.

The generic-H upper bound's statement that at most c surviving identities
change position is an **endpoint support bound**. It does not on its own bound
the number of physical transfers needed to implement an arbitrary permutation
without holes. A reconstruction implementation may use cycle rotations, a
temporary carried record or separately charged scratch, and may transfer one
identity more than once. This does not invalidate Theorem 1's static/slow
existence claim. It should not be summarized as a c-transfer algorithm. The
binary packed-run construction has the stronger direct one-transfer argument.

## Checker review

The finite checker includes invalid-capacity partitions in the lower-bound
interval check, checks both insertions and every deletion position, and uses
different payload identity sentinels for opposite homes of repeated residues.
Its decoder reads only residue, absolute position and selector; payload tags
are oracle identities, not encoded home bits used by the decoder. The duplicate
decoded-key length check prevents a dictionary overwrite from concealing an
identity collision.

Its finite checks support the cutoff arithmetic and transition implementation;
they do not prove the arbitrary-universe pigeonhole step by enumeration. The
parameterized argument above supplies that step. The checker uses one ordering
per count pair, which is adequate for its role because the proof covers every
within-run permutation and all movement decisions depend only on the deleted
position and run boundary. It is not an exhaustive enumeration of arbitrary
payload values or all within-run orders, and should not be described as such.

No additional broad test run was needed for this review. The concrete issue
to preserve in reporting is the distinction between generic-H endpoint support
and actual transfers; the finite-U counterexample also shows why both decoder
and universe qualifications must remain in the headline theorem.
