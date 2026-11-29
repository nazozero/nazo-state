# Resume cross-track scientific audit

Parent Issue: https://github.com/nazozero/nazo-state/issues/21
Branch: `research/cross-track-audit-20261129`.
Read `CONTRACT.md`, `JOURNAL.md`, and `evidence/frozen.json` before any new work.
The exact latest pushed SHA is maintained in the Issue body (a file cannot embed its own commit hash).

## Current state

C8 results, original-track claim ledgers, source provenance and independent cross-reviews are saved. Read complexity/CLAIM_LEDGER.md, encoding/AUDIT.md, lifecycle/CLAIM_LEDGER.md and sources/MATHEMATICAL_SOURCE_AUDIT.md. The new two/three-probe theorems, both tree traversal variants, fixed-code minimum-cut decoder, bounded-support residuals, marked-request Graver corollary and online-frontier counterexample are complete within their stated models. Integrated reporting and executable follow-up Issues are next.

#19 is frozen at 1b5bcdf. Its 228 rows and 933,888 samples passed our independent numerical audit; this does not finish or alter its active research. All other frozen evidence remains unchanged. No original timing matrix has been rerun. New Rust construction is exact 1.100.0 / Edition2024 and finite-only.

The three independent sub-audits have delivered their mathematical, source and numerical evidence. Root has independently compiled/replayed the ordered tree and validated the minimum-cut implementation against an independent exhaustive oracle. The dense-verifier complexity correction and two-ended residual counterexample remain recorded. No production source changes or merge.

## Next exact actions

1. Finish the integrated report, mathematical connection graph, challenged assumptions and prioritized stage-specific task descriptions.
2. Create independent follow-up Issues for residual publication, exact dynamic representation families, fixed-code construction and online frontier recourse. Do not take over #19's active global encoding search.
3. Cross-review the synthesis against the claim ledgers and preserve unknowns, scope restrictions and failed attempts.
4. Commit/push each effective step, update Issue #21, then create a draft review PR and record final recovery links.

## Recover frozen evidence

Clone this repository and fetch all eight full commit SHAs from `evidence/frozen.json`. For each SHA run `git archive <SHA>` into a separate scratch directory. The `path` identifies that track; never check out, change, or run experiments in another researcher's working tree. Preserve the original frozen SHAs even if branch heads advance.

Exact Rust compiler requirement: `rustc 1.100.0 (0ef1bc386 2026-11-09)`, LLVM 23.1.5. Select/install it in your own environment; no fallback to 1.95. The initial PATH contains no rustup/rustc. Exact read-only compiler access was verified; see encoding/construction-manifest.json for the actual compiler identity and commands.
