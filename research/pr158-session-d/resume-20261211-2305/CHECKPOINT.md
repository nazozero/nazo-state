# Session D — closed demand study checkpoint

Updated 2026-12-12 00:20:38 UTC. A integrates; D does not merge #158. This results branch retains all prior evidence at `9fc6f4505ca083e727b0b2887658c6879f545935`; do not rerun closed studies.

## Identities and completed outcome

- main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; reviewed PR `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20` (Draft/open/unmerged).
- Common `f7ca67585c30881278bb97f2153fb146707bac0a` → candidate `c75287c813c0bd89055128c993192cf76de910c5`; original compiled driver source `7e98d1d499cf23cafb4a4dce5ac444403b744f27`.
- Study `2738c1de0b52c206a9b7ccc928464f9f62fbaa47`, run [48854468538](https://github.com/nazozero/nazo-state/actions/runs/48854468538): complete, not pending.
- Independent audit `86b6349b6f6f7ace7a57bc0e1b957f1a1eac4d86`, run [48903074435](https://github.com/nazozero/nazo-state/actions/runs/48903074435): success, source/metrics/joint verified, **complete-AA-AB**; 108 SMOKE, 1728 AA + 1728 AB, all original AA/order gates passed. No original-experiment rerun.

## Decision and evidence

- **HOLD general performance adoption of the full f7→c752 leaf.** Preserve TCP Memory EVAL/FCALL gains; ordinary unused-Lua GET and Embedded Write EVAL regressions, TCP first-activation cost and both-sided tail extremes prevent a Pareto claim. Unused TCP saves one worker, not uniform process PSS.
- Complete 54-case decision and boundaries: [FINAL-20261212.md](on-demand-study/FINAL-20261212.md). Immutable original/audit artifact IDs, bytes and hashes: [FINAL-20261212.json](on-demand-study/FINAL-20261212.json). Original/raw artifacts remain in their runs; no duplicate archive.
- e08 contains bootstrap/count-only hook. The specified compact-metadata bridge and borrowed-arguments API remain unintegrated; old positive/negative results are closed. Exact LRU/EVALSHA general adoption rejected; D completion-count HOLD. A's newer `4b02be63` default-CGU1 and `80aaf7fc` worker chains are different, not covered by D's old result.
- [Outcome comment](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7639752782); [chain boundary reply](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7639821808).

## Remaining actions

- Ordinary CI [48903074342](https://github.com/nazozero/nazo-state/actions/runs/48903074342) is success: correctness and default ThinLTO release-correctness passed; two jobs skipped by existing rules. All started D studies and this audit are closed. No remaining D product experiment or reader run; do not repeat the original study to seek a favorable result.
- A owns terminal/active-worker/join/bind-failure/first-directory-reopen and final combined performance. If adopting the resource mechanism later, use the full cumulative leaf plus required tests described in `on-demand-study/integration-e08/REPORT.md`; last c752 commit alone is incomplete. Old STOPPED correctness does not cover A's new permanent control gate.
- D has no local compile/benchmark load and owns no heavy lock. Workspace `/workspace/scratch/e3ef9f17adf9/nazo-state-d*`; old `62d50354bee5` is absent. Native reads work; write auth failed once. Published wrapper uses connector plus native Git in isolated Actions to restore 18 frozen reader inputs, with unchanged readers/gates and exact local/remote tree verification.
