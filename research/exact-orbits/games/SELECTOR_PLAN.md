# Independent acceptance plan: one visible selector bit

Candidate supplied by sibling `s4_numeric`, 2026-11-29. Do not infer acceptance
from its search counts. Fixed decoder masks for home zero are
`(3,5,9,3)` at selector 0 and `(3,5,6,3)` at selector 1. Home one has the
complementary slots. There are four slots and four residues (eight exact keys),
and insertion/deletion moves at most one surviving exact record. The selector
may change once at each completed sequential update, charged as one bit write.

Independently enumerate **visible** `(selector,residue-array)` states, derive
their exact identities, exclude duplicate exact keys, and reconstruct every
legal endpoint by keyset and exact survivor positions. This differs from the
candidate's enumeration of exact arrays followed by mask tests. Explicitly
count selector multiplicity and validate any quotient removing it.

Use the already independently checked generic Rust kernel on the full physical
graph and validate its rank/successor output without trusting its computation.
Compare the projected winning family with the candidate's certificate when
available. A successful result proves only this charged-selector finite model;
it gives no verdict for the zero-selector `(4,4,1)` question.

Each invocation has a 45-second limit. No general synthesis or timing claim.
Retain the independent checker and compact receipt; avoid duplicating the full
physical proof if it is a formally justified lift of the complete projected
certificate. Root alone publishes checkpoints.

## Discriminating adjacent control

After accepting the positive, test the separate explicit candidate whose second
slice is `(3,5,9,12)`. This flips the duplicated residue 3 rather than residue 2.
The proposer reports static coverage of all 70 full logical sets but an empty
safety kernel. Independently reconstruct the complete physical graph and verify
every deletion rank/spoiling request; do not infer the verdict from those claims.
This specifically tests whether static coverage explains the positive and does
not broaden into an unrestricted selector synthesis search.
