# Recovery checkpoint R0

Status: ACTIVE. R0 records recovered state and a provisional construction;
it does not claim new executed evidence or a completed theorem.

1. Verify Issue #24 and branch
   `research/issue24-dynamic-information-20261129` against the latest published
   SHA before making further commits. Preserve the parent research branch.
2. Read the parent `research/round2-complexity/issue24/STAGE-REPORT.md`,
   `NEXT.md`, `FUTURE-OBSERVABILITY.md`, `ACTIVE-COEFFICIENTS.md`,
   `BOUNDARIES-AND-PRIOR-ART.md`, and the relevant independent reviews at C19.
3. Read #32 C4 `research/hardware-round4/SUPPLEMENTAL_RESULTS.md` and its
   source contract by exact SHA. Do not infer arbitrary-update, basis-change,
   native concurrency, durability, cache-miss or CPU-cycle evidence from its
   support-preserving scalar traces.
4. Complete the dense action-lift and bounded raw-supplementation proofs,
   checking same-state basis transport separately from actual logical bulk
   mutation. Charge control information, all query/update supports,
   source-free versus source-assisted bounds, and descriptor arithmetic.
5. Freeze the new source before its bounded execution. Pin compiler version,
   source hashes, binary hashes, full command, trace seed, controls, operation
   semantics, finite run budget and separate timing/census passes.
6. Use exactly Rust 1.100.0 / Edition 2024. The executable is available at
   `/home/agent/.cargo/bin`; PATH absence is not compiler absence.
7. Publish a separate evidence checkpoint and update #24/#19 with its actual
   SHA. A checkpoint number or intended push is not evidence of publication.

No old tests or historical measurement matrices have been rerun. No new
benchmark or formal proof checker has run at R0. No background execution is
promised by this recovery file. Independent agents' draft work must not enter
a source freeze without inspection.

Publication follows the parent `research/round2-complexity/PUBLISH.md`:
explicit file contents, exact parent, non-forced update with expected SHA,
fetch and verify published tree, then synchronize only this owned checkout.
