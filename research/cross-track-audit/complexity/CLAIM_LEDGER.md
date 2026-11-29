# Frozen #19 scientific assessment and the new sparse-decoder connection

Frozen commit: `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120`.
The original research remains active; this independent audit does not write its
branch/issue or use any later unpersisted work. Read `MODEL.md`, `SPARSE-SEARCH.md`,
the three original model/locality/code reviews, Rust library/driver, measurement
runner/build scripts and original compact evidence in that frozen tree.

## Accepted within the stated models

| ID | Result | Independent audit / exact scope |
| --- | --- | --- |
| CX-A1 | Fixed-cardinality exact map state requires at least log2 binom(U,n)+nb bits | Elementary distinguishable-state counting; says nothing about achievable dynamic layouts, lifetime or physical bytes. |
| CX-A2 | Truncated inclusion–exclusion RIR reconstruction is exact | Root set-based checker expanded 338,396 basis coefficients over k=1..5 and every d<k; integer and XOR identities agree. The finite identity does not depend on accepting the whole 2026 ETH submission. |
| CX-A3 | Eager hint/write/query support formulas are exact for this representation | Explicit subset supports and root counts reproduce H,F,Q; they are not lower bounds for every code. Direct target access, if permitted, is one word. |
| CX-A4 | Lazy correction uses the coefficient of each pending delta in the queried hints | Root independently checked 338,396 pending coefficients and all retained trace-based flush/scan counts. Pending-log scans and final hint maintenance remain charged. |
| CX-A5 | Column-weight-one exact recovery is equivalent to a coloring of the forbidden graph | Nonzero columns, pair-flip indistinguishability and group parity give necessity/sufficiency for all independent inputs, even nonlinear decoders. This is established clique-cover/index coding. |
| CX-A6 | For k=3,d=1 the one-hint-update optimum is H=6 | Root independently enumerated the 30 legal quadruples and complete five-group-cover failure, then verified sum-of-elements modulo 6 coloring. Classical Johnson coloring, not a new algorithm. |
| CX-A7 | Complement-pair endpoint uses L/2 hints and two queried words | Counting/recovery proof; independent values, target forbidden, separately stored raw cells. Updating the raw cell plus hint is not one total memory access. |
| CX-A8 | Linear exact decoding criterion is qG_s=1, qG_t=0 on forbidden t | Kernel/row-span proof covers all exact decoders for fixed independent input domain. Weighted-column sparsity belongs to a physical basis and is not invariant under arbitrary row changes. |
| CX-A9 | Published exploratory rows are arithmetically consistent | 228 rows, 36 reconstructed traces, 933,888 samples, 456 quantile objects, source hashes and support counts passed a new checker and separate source review. No original binary replay or engine validation is inferred. |

## Refuted quantified claims and surviving possibilities

| ID | Rejected statement | Counterexample / surviving direction |
| --- | --- | --- |
| CX-R1 | Stale hints plus current raw cells decode without correction | A single changed coefficient breaks the identity; the explicit linear pending correction is valid. Another compressed pending representation remains possible. |
| CX-R2 | Making every hint/raw cell SC-atomic makes a composite decoder linearizable | Complement pair initially zero: either writing its raw partner first or its parity first makes an unchanged target decode to one. Protection/publication is a separate research problem. |
| CX-R3 | XOR recovery supplies a borrowed reference to arbitrary native non-Clone V | The API provides no group operation or sound reconstruction of identity/Drop obligations. Metadata-only coding remains a legitimate route. |
| CX-R4 | Ordinary indexed lookup benefits from this representation's restricted-access probe count | Eager Q≥2 versus direct one-word read. This does not refute restricted-access recovery or weighted-memory models with a real physical mapping. |
| CX-R5 | A lower bound for independent arbitrary bits applies unchanged to promised permutations | Independent adaptive decision-tree review includes x0=x1 as an explicit scope countercontrol. The permutation model needs its different affine-span proof. |

## Unresolved at the snapshot, still unresolved by this audit

- **H=5, column-weight≤2, J(6,3) global encoding existence.** One original
  Z3 call returned UNSAT without an independently checked proof. We did not
  rerun it or use it as a proof premise. Our graph-cut reduction solves the
  decoder for a supplied G; the simultaneous choice of all 20 columns remains
  a different problem. Keep the original ongoing #19 task isolated.
- Whether any representation has substantial new algorithmic originality.
- A genuine arbitrary-key route to the supplied slot/side-information model,
  not an artificial target-read prohibition introduced to manufacture a win.
- Native ownership, coherent reads, exact TTL, transactions, stable publication
  and equivalent complete-engine performance for a surviving candidate.
- Full isolated setup/destruction/allocation/PMU accounting. See NUMERIC_AUDIT.

## New cross-track result from this audit

`GRAPHIC_DECODER.md` combines #18's component-constant kernel with #19's fixed
two-sparse-column recovery equations. Forbidden columns are contracted graph
edges; the target must join different components; selected hints are unary
costs and allowed raw reads are cut-edge costs. At most two pinned minimum cuts
find the exact optimum. The zero-input transcript proves deterministic adaptive
worst-case optimality in the independent-bit model.

The safe Rust finite prototype versus a separate exhaustive-q oracle passed
40,735 cases and 173,267 basis coefficients. A separate reviewer independently
optimized whole decision trees for 6,212 small weighted/unweighted cases.
These support the complete proof; neither is a global G-existence certificate.
The current dense verification implementation's polynomial cost is explicitly
distinguished from a sparse-adjacency implementation in the corrected proof.

This is a useful new **repository-level mathematical interface and construction**.
Graphic incidence, binary submodular cuts and linear index coding are prior art.
No claim of worldwide priority or measured engine speed follows.

## Reproduction and recovery

`verify_model_frozen.py` expands subset identities and reconstructs Johnson
coloring evidence without importing any original script. `verify_screen.py`
reads only the original immutable measurement files. `verify_graphic_decoder.py`
compares the new Rust cut implementation with a distinct exhaustive algorithm.
All receipts bind exact sources. Reconstruct the original #19 archive from the
manifest rather than using another researcher's working directory.
