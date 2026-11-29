# Second independent review: higher-dimensional frames and support costs

Date: 2026-11-29. Reviewer: `independent_bounds`; proof/checker author:
`sparse_compatibility`. This file is distinct from the other reviewer's
`REVIEW-HIGHER-FRAMES.md` and does not modify it. No checker was executed
for this review and no C15 experiment was repeated.

**Decision:** the parameterized proofs and the bounded checker source pass
static review within their explicitly stated representation models.

| Path relative to `issue24/` | SHA-256 reviewed |
| --- | --- |
| `HIGHER-DIMENSIONAL-FRAMES.md` | `5dd4030432cf7b8ed469ea0003e98e140e2a129d5b46905f3770e194408e8aa6` |
| `staged-checkers/check_higher_frames.py` | `962013a47c0d1c7b32d2f9da9dc23df42fce51cd6bf15301aa699eba55537ba3` |

A byte-preserving move of the checker to `scripts/` preserves that source
identity. Execution results require the separately published checkpoint.

## Findings

The explicit circle bases are invertible over every field. Their split
into two zero-differential generators and contractible two-term summands
does not divide by the circle length. The signed tensor contraction gives
degree-one homology dimension `d`, including characteristic dividing `L`
or `N`. Thus `rank(B)=(d-1)N-d+1` and `rank(C)=N-1` are correct. The total
logical dimension `dN-d` adds two independent factors, rather than assuming
an orthogonal direct sum inside one edge space.

The native decoder signs agree with the oriented square boundary. `DB=0`
and translation commutation prove bilinear cancellation. Counting incident
faces and endpoints yields the claimed derivative support bounds. A local
face transfer uses only its corresponding face-type derivative support,
and a vertex transfer uses the vertex derivative support.

For `L>=3`, face supports identify their axis pair and location, and vertex
star supports identify the vertex. The two factors then give exactly
`(binom(d,2)+1)N` distinct projective update directions, also in
characteristic two. Logical neighbor counting establishes the one-changed-
field-cell bound even with nonlinear decoding and adaptive write addresses.
The full frame attains it; the necessary excess is
`binom(d-1,2)N+d`. The argument counts fixed finite-field cells and all
value-dependent metadata, not arbitrarily packed machine words.

The two-charge support theorem is exact: conservation forces the nonzero
edge component containing the source to contain the target, and a shortest
path attains the resulting lower bound. It is an explicit support theorem,
not a general information or cell-probe lower bound.

The canonical-path sign is also correct. The old path plus the new top
edge minus the new canonical path is the **negative** boundary of the
vertical strip. Since the two-dimensional face-boundary kernel consists
of constants, every explicit-array repair differs by a constant gauge.
Its minimum changed cells is `min(v,N-v)=v` in the given range. Implicit
strip and range-update encodings remain outside this representation-
specific barrier, as the document explicitly says.

## Static checker review

The checker constructs oriented incidence and face-boundary matrices
directly, tests ranks and projective columns, and compares its translated
formula with a raw edge-product oracle. The field choices include
characteristic dividing the side length. Route construction, the native
endpoint update and the negative strip are expressed independently, and
all constant gauges are enumerated.

Agent `future_observability` found that the initial deterministic potential
formula became trivial in GF(2). The author corrected it to use two
distinct face and vertex columns and added explicit nonzero assertions
for both compatible updates. This reviewer inspected those corrected
lines; the reviewed hash includes the fix and the JSON `status` field.
The corrected cases test nontrivial updates in characteristic two.

Finite sign/rank checks supplement the proofs. They do not certify a
hardware speedup, settle general implicit-representation lower bounds or
establish fieldwide originality.

