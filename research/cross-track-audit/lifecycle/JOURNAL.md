# Audit journal

## L0 — frozen evidence and proof map

Four tracks contain 199 research files, including compact raw aggregates and finite-model outputs. The #5 manifest path is `research/spacetime`, not the branch suffix `spacetime-model`.

The first cross-track distinction is between static answer sufficiency and validity through a transition. A conservative scalar may carry enough information to prune now but cannot certify an upward repair after an invisible-to-the-scalar update (#12). A static acyclic dependency graph cannot justify two concurrent incomplete validations (#17). A finite physical cursor cannot guarantee completion of moving identity obligations (#17). A lifetime expiration predicate cannot justify destruction while a previous borrower can still dereference (#2/#5).

These are related proof obligations, not one universal impossibility theorem. The audit will retain separate computational models and premises.

No original benchmark has been rerun. No live #19 work has been read.

## L1 — dependency-frontier bound and migration barrier

The complete proofs in `FRONTIER_DERIVATION.md` were checked against 5,231 naturally labelled posets / 101,658 ideals through six events. Width, order dimension and total representation bits are explicitly distinguished. A four-event online-chain adversary prevents treating an offline chain cover as a free online log construction.

`MIGRATION_BARRIER.md` proves a fixed-slot scan can preserve due-target coverage during arbitrary relocation if crossing migrations cooperate and the cursor is advanced under the scanned slot's lock. Independent finite microsteps checked 11 positive cases and preserved two negative variants, including the otherwise data-race-free cursor-after-unlock failure (2,473 states / 4,061 transitions total). This is a restricted positive control derived from known barrier reasoning; no original algorithm claim or full-engine performance claim is made.

Next: independent numerical audit and the remaining source/claim ledger; then challenge the encoding construction's publication and ownership requirements.

## L2 — path-boundary residual and two publication-gap counterexamples

The encoding reviewer independently confirmed that the new three-probe tree construction uses full vertex-edge incidence, so its affine offset cancels in update differences. This is distinct from the transposed grounded-cycle structure used for the two-probe lower bound. `PATH_BOUNDARY_CERTIFICATES.md` proves both the internal-ghost obstruction and the positive constant-support residual for ordered prefixes. Independent checks cover 32,766 edge subsets / 119 prefix states; both edge-first and certificate-first split updates admit a three-vertex false decode. The residual is useful evidence, but no concurrent descriptor protocol has been proved.

## L3 — numerical audit and result classifications

`audit_numbers.py` independently processes #2's 336 runs, #4's 3,036 timed rows, #5's 1,150 rows and #17's 651 rows (including smoke). It recomputes 663,564 raw latency samples from #17, all retained comparison medians, and 30 measurement-source SHA-256 identities against frozen Git objects. Original headline arithmetic is consistent. The parser initially rejected blank sample quantiles in maintenance-only rows; this legitimate zero-sample schema case was handled explicitly, with no data alteration.

Adding #4's recorded setup changes one early 65,536-slot sparse-occupancy comparison from a loss to a descriptive median win, whereas the strengthened three-case matrix still has no win under active, active+drain, or setup+active+drain. Missing constructor/destructor scopes are not replaced by zero. `MEASUREMENT_AUDIT.md` and `CLAIM_LEDGER.md` give the exact findings and unresolved gates.

No full engine or originality breakthrough is claimed. Root review of the new migration and path-boundary proofs remains the next gate before final synthesis.

## L4 — adversarial cross-proof review and a positive refinement

Read the new cycle-rigidity and exchange-tree proofs, the actual Rust tree
locator, fixed-code minimum-cut proof and Rust implementation, and the marked
Graver recourse note. No proof blocker was found inside their stated models.
The cut verifier's dense BFS does not have the usual sparse Edmonds–Karp
implementation bound; root accepted and corrected the document to distinguish
the mathematical algorithm from the finite verifier. The former document hash
and corrected-document/current-source hashes are preserved in the review and
independent check receipt.

The original two-ended tree traversal writes two disconnected prefixes. Its
smallest four-boundary witness is n=5, swap(2,4), with partial edges (4,1),(2,0).
This prevents applying the single-prefix two-boundary claim to that source.
The reviewer then derived the positive invariant
`boundary(F)=e_s+e_a+e_t+e_b`: the same old traversal always has at most four
boundary vertices and needs only constant temporary path state. This provides
a legitimate alternative to the new ordered two-boundary implementation and
its explicit logarithmic temporary path, without resolving either publication
protocol. Root and the encoding reviewer were notified before any selection.

Independent checks examined 62,770 two-sparse row sets, 8,163 exact swap-support
cases, all 349,503 tree endpoint pairs for n=3..128 with 2,502,739 partial states,
5,856 exact adaptive-vs-linear decoding instances, and a direct marked-Graver
update with an unnecessary silent summand removed. All passed. A bounded static
transcript-hitting-set lemma is recorded with an explicit exclusion of general
reader-synchronization claims. No original benchmark was rerun.
