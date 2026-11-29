# Frozen follow-up: commit coverage through a redundant chord coordinate

Starting accepted checkpoint: C9
`469ab19faa2f0be27a2032b155667f7803f1b263`.
This new mathematical construction does not alter the accepted Rust tree type.
Its proof and finite checker will be saved before the expanded run.

## Representation and candidate transition

Add one fixed cell f between two visible tree leaves u,v. Its decoder column
is `e_u+e_v`; initialize it to zero. Each endpoint's row degree changes from
one to two, preserving the at-most-three-symbol footprint. Charge the new
atomic word and any pair/slot directory. The full decoder is `A=[B | b_f]`,
with the original hidden-root tree as a basis.

Let requested deltas be du,dv and D=du XOR dv. With both deltas nonzero,
choose epsilon=du, install D along the root-to-v path if D is nonzero, then
install epsilon in chord f with a fresh final seal. The visible residual is
`du*e_u + dv*e_v`, and the hidden root changes by D. Both visible changes
observe f, so the local-seal coverage condition holds. Choosing which endpoint
supplies epsilon can leave the shorter root path as the compensation path.
Equal nonzero deltas need only the final chord store. A single nonzero target
can use the existing single-target tree route; a logical no-op needs no store.

The original scalar Rust type has no chord footprint or pair API. This is a
parameterized construction and finite algebra experiment, not an implemented
Rust two-state transaction.

## Kernel interpretation

The fundamental cycle consisting of chord f and the tree path u-v lies in
`ker(A)`. Adding epsilon times this cycle to the canonical tree increment
keeps the logical residual unchanged while changing its physical support:

`q_epsilon = epsilon*f + (du XOR epsilon)*P_u + (dv XOR epsilon)*P_v`.

Choosing epsilon equal to one endpoint's delta removes one branch. Investigate
the precise support minimum within this one-chord representation and fixed final
seal grammar, not a universal atomic-publication or performance lower bound.

## Scope and negative controls

All single/pair updates share one serial nonwrapping generation sequence. Reads
and operand preparation include the chord in the complete fixed decoder row.
There is no cleanup or abort. A matching of fixed leaf pairs preserves the row
degree bound but adds one cell per pair and charged addressing information.
Arbitrary multi-state footprints or cross-owner commits are not automatically
covered. The current16-bit toy can also pack two labels in an ordinary atomic
word; a one-store encoded swap is not a speedup comparison with that baseline.

Retain wrong results from omitting the chord from a query footprint, sealing
before the compensation path, and any invalid cross-operation generation reuse.
Exercise alternating single and pair changes so old chord terms cannot be
mistakenly assumed absent.

## Finite acceptance plan

Freeze two small layouts (n5/n6), fixed initial visible values, selected target
values0..3 and all request prefixes through depth two, with at most24 choices
per level. Independently compute every coherent split-store image and compare
all visible labels with a direct array. Keep this separate from reader-load SC
exploration and Rust history acceptance. Each command is capped at60seconds;
the desired experiment is small, with source and full negative witnesses saved.

## Parameterized fixed-group continuation, frozen before its finite check

A fixed group G of visible leaves can share one additional coded cell f with
column `b_G=sum_(v in G) e_v + (|G| mod2)*e_root`. The hidden-root term is
required for odd group size. Set `p=B^-1 b_G`; its tree-edge coordinates are
subtree group-membership parities. For an arbitrary prepared group residual r,
let `q0=B^-1 r`. The one-cell kernel parameter gives

`q_epsilon=(q0 XOR epsilon*p, epsilon)`, epsilon nonzero.

Install the nonzero tree corrections, then f with the final seal. Its observed
support covers the entire group. With `S={e:p_e=1}` and
`F=number of e with p_e=0 and q0_e!=0`, the candidate family costs

`1 + F + |S| - frequency_of_epsilon_among(q0_e for e in S)`.

A nonzero mode minimizes that explicitly restricted family; a zero overall
request is instead normalized to a zero-store no-op. A single-store nontrivial
case has all group deltas equal to the same nonzero parameter. It does not
publish an arbitrary independent multi-value payload with one information-free
store. Preparation, group discovery, fixed extra row access, complete footprints
and finite tags remain counted.

The independent finite plan has n6/group{2,4,5} and n9/group{4,5,6,7,8}; enumerate
values/deltas0..3 and nonzero epsilon1..3, verify the minimum-support formula
and all selected coherent store prefixes. It includes an odd five-member group
whose five16-bit direct labels exceed one64-bit word, without claiming a speed
comparison or a Rust multi-state API. Budget:10seconds /20,000 coherent images
inside the60second command cap. No additional direction is part of this final
small extension of the current research checkpoint.
