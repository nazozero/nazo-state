# Resume cross-track scientific audit

Parent Issue: https://github.com/nazozero/nazo-state/issues/21
Branch: `research/cross-track-audit-20261129`.
Read `CONTRACT.md`, `JOURNAL.md`, and `evidence/frozen.json` before any new work.
The exact latest pushed SHA is maintained in the Issue body (a file cannot embed its own commit hash).

## Current state

The bounded audit is complete. C10 contains the final reviewed scientific assessment and five independent follow-up Issues; C11 records draft PR #30 and final recovery metadata. Start with README.md, REPORT.zh_CN.md, CONNECTIONS.md and HANDOFF.md, then the detailed claim ledgers. The new two/three-probe theorems, both tree traversal variants, fixed-code minimum-cut decoder, bounded-support residuals, marked-request Graver corollary and online-frontier counterexample are complete within their stated models. No general engine or worldwide-priority result is claimed.

#19 is frozen at 1b5bcdf. Its 228 rows and 933,888 samples passed our independent numerical audit; this does not finish or alter its active research. All other frozen evidence remains unchanged. No original timing matrix has been rerun. New Rust construction is exact 1.100.0 / Edition2024 and finite-only.

The three independent sub-audits have delivered their mathematical, source and numerical evidence. Root has independently compiled/replayed the ordered tree and validated the minimum-cut implementation against an independent exhaustive oracle. The dense-verifier complexity correction and two-ended residual counterexample remain recorded. No production source changes or merge.

## Next exact actions

1. Follow-up Issues #25/#26/#27/#28/#29 are created, explicitly specified/not started. Exact bodies, initial refinements and returned identifiers are saved in followups/; HANDOFF.md links them.
2. Draft review PR #30 is open and unmerged. Review its scientific artifacts without treating unperformed CI or external Lean rebuilds as successful checks.
3. Choose one follow-up Issue, create an isolated branch from its fixed parent and run only the smallest relevant controls described in VERIFY.md. Highest priority: #25, one outstanding repair with readers spanning consecutive repairs.
4. Save a falsifiable hypothesis, exact model and independent acceptance checker before new expensive work. Continue checkpoint discipline. Do not take over #19's active global encoding search. No automatic main merge or production integration follows.

## Recover frozen evidence

Clone this repository and fetch all eight full commit SHAs from `evidence/frozen.json`. For each SHA run `git archive <SHA>` into a separate scratch directory. The `path` identifies that track; never check out, change, or run experiments in another researcher's working tree. Preserve the original frozen SHAs even if branch heads advance.

Exact Rust compiler requirement: `rustc 1.100.0 (0ef1bc386 2026-11-09)`, LLVM 23.1.5. Select/install it in your own environment; no fallback to 1.95. The initial PATH contains no rustup/rustc. Exact read-only compiler access was verified; see encoding/construction-manifest.json for the actual compiler identity and commands.
