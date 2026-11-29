# Final independent synthesis check

Scope: final `REPORT.zh_CN.md` and `NEXT_RESEARCH.md` against the accepted
#3/#16/#18 ledger and the new two/three-probe, two/four-residual, and fixed-G
cut results. Read-only review; no new experiment and no report edits.

Parent handoff checkpoint: `e4743a0748e783bebbd7746edddb78c878ee7ef4`.
Exact text inspected is identified by SHA-256 (this is not an assertion that
an uncommitted report already belonged to that checkpoint):

- `REPORT.zh_CN.md`:
  `e309e4ed22e46260b1514e3a6893c3c5953209120a55d842cf8cc8032c7ebbe9`
- `NEXT_RESEARCH.md`:
  `f9f12b77def438ed2895f039ef3b111d3d4b9d69e42e8c7ff01db6008316b6e2`

## Substantive corrections requested

### 1. Make the binary/characteristic-two scope explicit where the theorem is summarized

`REPORT` section 3's #18 paragraph says “fixed invertible two-sparse square”
without stating binary coefficients. C7 is not a theorem for an arbitrary
weighted sparse matrix. For example, over F3 the invertible matrix
`[[1,1],[1,2]]` has two-entry row supports but the support graph consists of two
parallel ungrounded edges, not the claimed grounded tree. The component-potential
proof specifically uses equality imposed by XOR equations.

Requested minimal changes:

- In the C7 summary say **fixed binary-coefficient, at-most-two-nonzeros-per-row,
  square materialized decoder**.
- At the start of `REPORT` section 4.1 explicitly specify
  `F=GF(2^w)`, `A_ij in {0,1}`, fixed affine decoding and distinct labels in F.
  This also fixes the algebraic domain of the following XOR residual formulas.
- In `NEXT_RESEARCH` R3's generator specify **binary G with each column's weight
  at most two**. The current cut evaluator cannot silently be applied to a new
  family with general coefficients or three-entry columns.

This adds the model premises already present in the detailed proofs; it does
not change any accepted result or prohibit separately proving a broader model.

### 2. Attribute selector duplication and O(251m) tuning to C2

`REPORT` section 3 groups C1/C2 together and says “they contain” duplicate
locator state and `O(251m)` tuning. These particular costs belong to C2's
`TunedPage`, which retains `inner: AlgebraPage` and an additional selected `q`.
Its `retune` is triggered by changes of roots/representatives; the `m>=3`
histogram path incurs the stated bound, with special smaller-m paths.
C1 does not perform that selector-tuning procedure.

Requested wording: scalar field operations affect the current prototypes;
**C2 additionally** retains selected-locator state and performs the charged
tuning work on relevant changes. This avoids turning a contingent C2 expense
into an apparent cost of C1 or of interpolation itself. `NEXT_RESEARCH` already
correctly assigns this investigation to the current C2.

Evidence: frozen #18 at `ab9326a93272ba72ffbbf5184d9ee17a2ba768be`,
`kernel/src/lib.rs`, `TunedPage::{insert,remove,retune}`; independent
`encoding/AUDIT.md` section 6.

### 3. Move the thirty source-hash checks out of the #17-only row

`REPORT` section 6 puts “30 measurement-source hashes” in the #17 row.
The thirty checks are the **combined** #2/#4/#5/#17 measurement-source identity
checks, as `lifecycle/MEASUREMENT_AUDIT.md` states and the lifecycle reviewer
confirmed. The #17-only quantities are 651 rows (72 smoke) and 663,564 retained
raw latency samples. Move the thirty-check statement below the table or label
its combined scope explicitly.

## No additional substantive conflict found in the assigned scientific scope

The #3 K4 counts and last-hole/half-capacity distinction agree with the ledger.
The #16 final rank theorem retains uniform rank equivariance and at least four
distinct residues; unrestricted `(4,4,1)` remains open. RUP redundancy is not
misrepresented as full UNSAT. The S4 partial construction and prior planned
Ramsey extension retain their proper status.

The reports do not claim a universal performance win for C1/C2 or #3's measured
layouts. They preserve stage-appropriate acceptance and do not reject an entire
theory merely because its current prototype is slow. The detailed numeric audit
defines phase comparisons against the strongest recorded per-phase control and
lifecycle comparisons against the strongest single consistent backend; no
contrary numeric comparison is introduced in these two summary files.

The two/three-probe result is a minimum **affine-rank** result, not an
information-theoretically optimal encoding claim. The old two-ended schedule's
four-boundary control, new at-most-four formula with constant scratch, and
ordered at-most-two formula with charged path scratch are distinguished. No
concurrent edge/certificate protocol is claimed. The fixed-G cut result retains
independent raw inputs, deterministic exact worst-case cost, and the unresolved
global #19 question. Dense implementation complexity is corrected and preserved.

Global originality is not asserted. The summary identifies classical ingredients
and calls the contributions new combinations/interfaces within this research.
No further changes are requested beyond the three scope/accounting corrections
above.
