# Resume cross-track scientific audit

Parent Issue: https://github.com/nazozero/nazo-state/issues/21
Branch: `research/cross-track-audit-20261129`.
Read `CONTRACT.md`, `JOURNAL.md`, and `evidence/frozen.json` before any new work.
The exact latest pushed SHA is maintained in the Issue body (a file cannot embed its own commit hash).

## Current state

C9 integrated assessment, connection/assumption graph, staged task specifications, coverage closure and portable verification runbook are saved. Start with README.md, REPORT.zh_CN.md, CONNECTIONS.md and HANDOFF.md, then the detailed claim ledgers. The new two/three-probe theorems, both tree traversal variants, fixed-code minimum-cut decoder, bounded-support residuals, marked-request Graver corollary and online-frontier counterexample are complete within their stated models. Independent follow-up Issues and a draft review PR are next.

#19 is frozen at 1b5bcdf. Its 228 rows and 933,888 samples passed our independent numerical audit; this does not finish or alter its active research. All other frozen evidence remains unchanged. No original timing matrix has been rerun. New Rust construction is exact 1.100.0 / Edition2024 and finite-only.

The three independent sub-audits have delivered their mathematical, source and numerical evidence. Root has independently compiled/replayed the ordered tree and validated the minimum-cut implementation against an independent exhaustive oracle. The dense-verifier complexity correction and two-ended residual counterexample remain recorded. No production source changes or merge.

## Next exact actions

1. Create five independent follow-up Issues from NEXT_RESEARCH.md: residual publication, closed exact representations, sparse-code construction, identity-preserving marked recourse, and online frontier reassignment.
2. Save the exact bodies and returned identifiers, update HANDOFF.md, and push the next checkpoint. Do not take over #19's active global encoding search.
3. Create a draft review PR, then check all artifact links/receipts and confirm only this research directory changed relative to baseline.
4. Record final recovery links and exact branch head in Issue #21. No main merge or production integration follows.

## Recover frozen evidence

Clone this repository and fetch all eight full commit SHAs from `evidence/frozen.json`. For each SHA run `git archive <SHA>` into a separate scratch directory. The `path` identifies that track; never check out, change, or run experiments in another researcher's working tree. Preserve the original frozen SHAs even if branch heads advance.

Exact Rust compiler requirement: `rustc 1.100.0 (0ef1bc386 2026-11-09)`, LLVM 23.1.5. Select/install it in your own environment; no fallback to 1.95. The initial PATH contains no rustup/rustc. Exact read-only compiler access was verified; see encoding/construction-manifest.json for the actual compiler identity and commands.
