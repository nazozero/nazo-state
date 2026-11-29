# Resume cross-track scientific audit

Parent Issue: https://github.com/nazozero/nazo-state/issues/21
Branch: `research/cross-track-audit-20261129`.
Read `CONTRACT.md`, `JOURNAL.md`, and `evidence/frozen.json` before any new work.
The exact latest pushed SHA is maintained in the Issue body (a file cannot embed its own commit hash).

## Current state

C3: analytic two-probe theorem, three-probe tree construction, finite Python and safe Rust verification artifacts, frontier derivation and an online width-two obstruction are saved. Root independent integration review is pending. C0 inventory and research contract published at 80a3e8ae17506d4f47fdb3187f8bca901eda2400. Eight remote heads frozen. Associated research Issues: #6 #7 #8 #11 #12 #13 #14; review PRs #9 #10 #15 #20; baseline PR #1. Original #19 is still active, audited only at its immutable published snapshot.

Three independent sub-audits have started: encoding/algebra (#3 #16 #18), lifecycle/concurrency (#2 #4 #5 #17), primary mathematical sources (all round-two). Root handles #19, synthesis and integration. No performance experiment is running here and no production source is edited.

## Next exact actions

1. Finish immutable GitHub PR/comment capture and source inventory; check all source-referenced paths, proofs, failed searches and numerical evidence.
2. Independently inspect #19 MODEL/SPARSE-SEARCH/prototype/runner and reconstruct relevant numerical evidence without repeating its 228 runs. Its original research remains unfinished.
3. Review sub-audit results, then construct and falsify explicit cross-track propositions; do not infer originality from shared terminology.
4. Commit/push every valid step, update Issue #21, then create staged follow-up tasks with exact recovery commands.

## Recover frozen evidence

Clone this repository and fetch all eight full commit SHAs from `evidence/frozen.json`. For each SHA run `git archive <SHA>` into a separate scratch directory. The `path` identifies that track; never check out, change, or run experiments in another researcher's working tree. Preserve the original frozen SHAs even if branch heads advance.

Exact Rust compiler requirement: `rustc 1.100.0 (0ef1bc386 2026-11-09)`, LLVM 23.1.5. Select/install it in your own environment; no fallback to 1.95. The initial PATH contains no rustup/rustc. Exact read-only compiler access was verified; see encoding/construction-manifest.json for the actual compiler identity and commands.
