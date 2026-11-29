# Independent review: witness-only finite search mode

Date: 2026-11-29T02:00:26.460853+00:00
Reviewer: `algorithms_sources`, same independent research track. Scope: parent branch files only; no other branches, issues, or concurrent candidate work read.
Baseline checkpoint: `a9af458547d2a40d952d3622ba9d69b958dad2d7` (CP5).

## Decision

**No blocking defect found in the witness-only gate or formula binding.** The reviewed change is suitable to freeze as a distinct, preregistered witness-only experiment before launching the open instance. This is a code and certificate-handling review, not permission to merge, an open-instance result, or a novelty claim. No open-instance SAT solving was performed by this reviewer.

A successful positive witness remains sufficient finite evidence because the unchanged independent keyset/position checker checks every selected state's legal update obligations. A negative answer from the solver without a proof remains **no mathematical verdict**. Existing bounded model restrictions and the solver/checker trusted-base caveats from `origin-presearch-review.md` remain in force.

## Source and build identity reviewed

| Item | SHA-256 |
| --- | --- |
| `prototype/src/origin.rs` | `24c306025b96933aeb312e89b8b3248d5b7c720b98433cb386207e0e33a44c8c` |
| `run_origin.py` | `2142973bad7db3c36eace90ac5b855e28e6d0dd13a09da31a056aa251dae6102` |
| `prototype/Cargo.lock` | `bdd3dc58292e24604f3425442b89483787eaee5b45bdc58b6f51b9d2fddc14be` |
| `prototype/target/release/origin` | `25de10b367e15a1d8a76a0392341094d213f8c7d0f6bc8b0d5022fde04cb716f` |

These exact files were rehashed after the controls and were unchanged. The reviewed executable was the parent's already built release binary. This review did not independently rebuild it or claim a reproducible-build attestation. The parent should commit the reviewed source, record the release build and binary hash, and keep that executable fixed during the experiment.

## Formula identity

The entire original code prefix before `write_json`, including enumeration, visible projection, request generation, successors, CNF construction, positive verification and negative proof verification, is **byte-for-byte unchanged from CP5**. This was checked programmatically in addition to reviewing the diff. The new `cnf` and `witness` modes both parse the same bounded `(m,u,d,canonical)` inputs and invoke the same `encode` function before branching. No alternative constraint generator was introduced.

`write_cnf` writes the formula's variable count, actual clause count, ordered signed DIMACS literals, and a zero terminator for each clause; it flushes the buffer and synchronizes the file. Enumeration and clause generation use fixed loops and ordered maps/sets. Two independent export processes for `(m,u,d)=(4,4,1)` with canonical singletons produced identical files:

- Variables: **3,393**.
- Clauses: **31,579** = 11,152 decoder exclusions + 20,424 closure clauses + 1 empty-state unit + 2 canonical units.
- Visible patterns: **557**.
- File size: **758,102 bytes**.
- SHA-256: `0c51dc6c378f26187076d9ebddf2ff2a6d60f80d41d991b1461909df11e22cce`.

The exported files were parsed separately in Python: the header, number of terminated clauses, nonzero literal ranges and repeated byte identity passed. This is a syntax/count/determinism check; it does not replace the earlier model-to-CNF equivalence review.

The exporter and solver are separate processes. The runner binds them through the fixed executable and identical parameter tuple, rather than having the solver ingest the exported file or attest an in-memory hash. That is adequate for the controlled experiment provided the recorded executable and files are not changed between export and solving. Equal clause counts alone would not have established this identity; unchanged encoder code plus the preserved full export does.

## Verdict gates

- `solve` retains proof production and the guarded negative certificate check. The changes only wrap the previous proof setup, closing and removal in `proof_enabled` conditions.
- `witness` never sets up a proof writer, never calls the negative checker and never reads a preexisting `.proof` file. Positive model extraction still calls `verify` before writing `finite_feasible_witness_verified`.
- Solver `false` in witness mode writes `solver_reported_unsat_without_certificate_no_verdict` with `accepted_mathematical_verdict: false`. It does not claim finite impossibility.
- `origin check` still accepts only `finite_feasible_witness_verified` and `finite_unsat_with_checked_proof`; it rejects the unsupported negative classification and all unfinished classifications.
- Unknown seventh arguments are now rejected rather than silently disabling canonicalization.

## Independent CLI controls

All seven reviewer invocations passed their expected exit conditions. Outputs, exact commands, hashes and control source are in `origin-witness-review-work/verification-results.json` and `review_controls.py`.

| Control | Observed result |
| --- | --- |
| `witness 2 1 0 ... canonical` | Positive certificate; 4 selected states, 8 verified obligations |
| Separate `check` of that positive result | Accepted |
| `witness 2 3 0 ... canonical` | Solver false, explicitly no certificate and no verdict |
| Separate `check` of that unsupported negative result | Rejected with nonzero exit |
| Two `cnf 4 4 1 ... canonical` exports | Identical bytes and valid bounded DIMACS syntax |
| Unknown optional argument | Rejected before output creation |

Neither witness control created a `.proof` file. No test mutated the parent's tracked files. No timing or speed claim is derived from these tiny controls.

## Runner and reporting qualifications

The `witness-open` suite is a separate directory and mode. Existing manifests/results are preserved. The runner writes and fsyncs the initial manifest, exports the target CNF, hashes it, then writes and fsyncs the formula metadata **before** launching the 300-second witness process. Its source, lockfile, model document, runner and executable hashes make the experiment reviewable.

The manifest's `status: completed` means process exit zero. In witness mode this includes the explicitly unsupported negative answer; it must never be presented as a completed mathematical certificate without reading its classification. This is a reporting distinction, not a current unsound acceptance path.

The existing `RLIMIT_FSIZE` still applies to every output file, although the manifest field is named `proof_file_limit_bytes`; witness mode simply has no proof writer. The recorded wall interval is a resource limit for the subprocess, including encoding and final verification, not an isolated hardware benchmark. CNF export happens before that interval. Export failure leaves recoverable `started` metadata and yields no result; the code does not misclassify such a failure as a theorem.

Source and executable hashes establish identity but do not lock the files against concurrent modification, and manifest rewrites are synchronized rather than atomically renamed. These previously recorded provenance/crash limitations do not create a mathematical verdict in the present path. Preserve the checkpoint, exact export and complete positive witness if one is obtained; independently replay it with both the Rust checker and the frozen first-round Python checker before accepting a finite positive result.
