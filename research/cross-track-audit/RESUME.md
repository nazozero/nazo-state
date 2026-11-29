# Resume cross-track scientific audit

Parent Issue: https://github.com/nazozero/nazo-state/issues/21
Branch: `research/cross-track-audit-20261129`.
Read `CONTRACT.md`, `JOURNAL.md`, and `evidence/frozen.json` before any new work.
The exact latest pushed SHA is maintained in the Issue body (a file cannot embed its own commit hash).

## Current state

C5 results and new derivations are saved. Read complexity/NUMERIC_AUDIT.md, complexity/GRAPHIC_DECODER.md, encoding/ proofs and receipts, lifecycle/ proofs and receipts, sources/ interfaces. Original eight-track audit and root integration review are still in progress.

#19 is frozen at 1b5bcdf. Its 228 rows and 933,888 samples passed our independent numerical audit; this does not finish or alter its active research. All other frozen evidence remains unchanged. No original timing matrix has been rerun. New Rust construction is exact 1.100.0 / Edition2024 and finite-only.

Three sub-audits are finishing source/proof coverage and cross-review. Root is deriving and verifying the fixed sparse decoder minimum-cut construction and preparing final synthesis, staged follow-up Issues and review artifact. No production source changes or merge.

## Next exact actions

1. Finish full claim ledgers and coverage records from the three sub-audits; independently cross-review new theorems and counterexamples.
2. Implement and verify the recovery-to-minimum-cut construction in Rust1.100.0 / Edition2024; compare with independent exhaustive decoder enumeration. Do not try to settle #19 via its uncertified UNSAT.
3. Review sub-audit results, then construct and falsify explicit cross-track propositions; do not infer originality from shared terminology.
4. Commit/push every valid step, update Issue #21, then create staged follow-up tasks with exact recovery commands.

## Recover frozen evidence

Clone this repository and fetch all eight full commit SHAs from `evidence/frozen.json`. For each SHA run `git archive <SHA>` into a separate scratch directory. The `path` identifies that track; never check out, change, or run experiments in another researcher's working tree. Preserve the original frozen SHAs even if branch heads advance.

Exact Rust compiler requirement: `rustc 1.100.0 (0ef1bc386 2026-11-09)`, LLVM 23.1.5. Select/install it in your own environment; no fallback to 1.95. The initial PATH contains no rustup/rustc. Exact read-only compiler access was verified; see encoding/construction-manifest.json for the actual compiler identity and commands.
