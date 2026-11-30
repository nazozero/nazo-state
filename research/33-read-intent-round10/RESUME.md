# P10 completed checkpoint

The fixed campaign and independent audit completed on 2026-11-30. **General performance adoption failed.** Keep the frozen research source for reproduction; recommend zero production changes to F. Do not resume or repeat completed benchmark identities.

## Source and executable identity

- Receiving baseline: `654e70c`, public F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5` plus exact F9 production Q/T APIs/tests. F9's unpublished research/history was not copied into this branch.
- Measured source: `1b8be0e032726016f4327ec70a4fd7781330f3de`.
- `audit/FROZEN.json` binds all 26 source/plan/runner inputs.
- Normal ELF SHA256: `e0d9aa15e540a948b51a6e729e7560bcb5cf3aa36db3f10436461eeb2d1ccacc`.
- Census ELF SHA256: `e5fa14dec3f0fafaae7dba7381dd88ee6d550a618d7c36bf4dd7fd50004ca718`.
- Actual executables, not recompilations, are in `audit/binaries/` with round-trip hashes. Mutable Cargo target output is not a formal executable identity.

## Completed work

Core gates: debug/release all-features each 90 tests + 3 doctests; no-default 47 + 3; format and strict all-target Clippy passed. Twelve short correctness admissions include four separately built census runs. Controlled exclusive negative variant failed ordinary-reader progress after gate release/join, as expected.

Exactly 192/192 formal processes succeeded with no failed or uncertain attempt. Totals: **2,496,000,000 measured calls, 62,400,000 warmup calls, 1,248,000,000 exact latency samples**. All 384 warmup/measurement CPU windows qualified. Controller session 22652 and author-analysis session 13285 completed with exit 0. They are no longer live work.

Author `analyze.py` and independent `audit/independent_numeric.py` completed under the existing shared timing lock, on CPU8. The independent review verifies raw distributions, all 510 paired values, source/ELF/manifest/argv/compact identities and small admission-trace reconstruction. It does not claim to replay all formal traces or prove arbitrary concurrent histories.

## Outcome and deliverables

- `REPORT.zh_CN.md`: complete first-principles analysis, all-condition throughput/CPU, mixed-role tails, adverse observations and limits.
- `F_HANDOFF.md`: **do not merge as a general optimization**; research-only 67-line candidate and receiver checks.
- `audit/UPGRADE_SEMANTICS.md`: exact TTL counterexample against the unmodified "callback under U, upgrade only before publish" transformation. It does not reject every upgradable design and is a source/sequential proof, not an executed experiment.
- `results/processed/`: all derived tables, every direct paired ratio and qualification.
- `EVIDENCE.md`: raw restoration and audit instructions; the archival step preserves all raw/receipt/compact originals. Final archive receipt is `audit/EVIDENCE_ARCHIVE.json`.

Repeated adverse conditions include stable64 mixed_ro10/t4 and 4096-byte mixed_ro5/t4 throughput/CPU, plus RandomState mixed_ro5/t4 single-write and writable-transaction P99.9. Positive RandomState/ro50 cases remain in the evidence. Zero-readonly same-code controls also vary; no exact performance-causality percentage is assigned. No post-hoc winning matrix or bad-row removal was used.

The scratch array-guard prototype remains uncompiled/unmeasured and is not in the candidate or evidence. F10 failure-cleanup hunks were only apply-checked, not applied or combined with this source. F/U/main working trees were not modified.

## Publication state

Read `audit/PUBLICATION_STATUS.md` for the final remote delivery state. Until that file records an actual successful operation, local source commits and patches must not be described as remotely published. If automatic review rejects publication, do not switch channels to evade it; preserve the exact action/reason and explain the block to the user.
