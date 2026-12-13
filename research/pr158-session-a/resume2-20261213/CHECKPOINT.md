# A continuation 2 — acceptance remains open

Actual update: 2026-12-13 06:36:28 UTC. Scope remains PR #158 related branches only; no new session, main merge, publication, H host use, or H branch writes.

## Frozen recovery

- main `6b95449d`; PR `e7113e8e`, Draft. PR Engine and Redis runs passed at that exact SHA. A remote controller `6f8fe0ab` has the exact tree of former local `f345f5eb`; the original local branch remains retained. No old A workload was running locally.
- Existing queue-only producer `49069652649`, source `b868dd33`; correctness `49069943487` has 16 successes/2 conditional skips. Measurement `49069943476`: 180 TCP + 354 API completed, all work/state checks passed, measured CPU steal 0. `recovery.json` retains job IDs, source IDs and upstream ZIP digests. Original reporter reproduced all three summary files byte-for-byte for both surfaces.
- Existing first-use control `49069652692`: 240 fresh processes, exactly eight per arm/round. Both report files reproduced byte-for-byte. Four queue resource/lifecycle processes passed, cold and hot thread count remain four.
- Source/plan/raw/summary bytes are retained in this directory; `READBACK.json` records every retained file hash. No new measurement was started during recovery.

## Decisions and adverse results

- Lua worker creation remains HOLD: thread-only/combined first EVAL wall +9.60%/+9.17%, CPU +45.87%/+38.73%; entire startup-through-first wall +2.37%/+2.18%. Startup alone cannot be used to hide deferred first-use cost. Thread creation failure point still differs.
- Queue-only remains HOLD. Candidate/PR TCP QPS by six fixed cells: +1.22/-0.89/-2.03/+0.44/-0.64/+1.29%. CPU -0.47/+0.84/+0.89/+0.34/+0.04/-1.08%. No consistent ordinary-path gain; no aggregation with thread savings. Native parent/candidate ELF is identical, so its fluctuations are not a Lua effect.
- Longer 4KiB/P64 work made this new TCP same-ELF comparison stable (P99 -0.98%). The previous +94.50% AA P99 remains valid and retained; it has not been deleted or retroactively passed. API one-caller SET AA still has -5.91% QPS/+6.01% CPU and cannot qualify a small gain.
- Global acceptance FAILS: PR/main 16/P16 GET/SET/MGET/mix -39.27/-42.61/-37.26/-41.13% QPS on this host. Native four-caller variable-length SET -65.32% QPS/+200.65% CPU. Different hosts and independent leaf gains are never pooled.
- H `81ffdc2f` is only an independent review candidate. `f0755bc4` composite is not accepted. Read J10/J11 two-host results including ordinary TCP adverse signs and rejected inner-probe experiment; do not repeat it. H retains observation/access/usage work on pu5/iqu.

## Next

1. Keep the production PR at its last qualified prefix until a new leaf passes its own review.
2. Continue A's admission/lifecycle architecture investigation from the actual per-command ownership protocol. Preserve the parser-boundary, finishing-shutdown and SeqCst missed-wakeup counterexamples. Do not re-run rejected sticky, retained-parser-activity or inner-probe experiments.
3. Evaluate a non-sticky aggregate admission indication only if exact concurrent field ownership can be proved and directional tests pass. Keep detailed script/pause/generation behavior intact; no change to statistics or H scope. Measure any resulting candidate in A's existing independent Actions lanes with actual default products and fixed same-ELF controls.
4. Independently decide H INFO query leaf and eventual combined default-release acceptance. Completion requires the global ordinary TCP regression and native variable-write issue to be resolved or explicitly left failed, never hidden by isolated improvements.

Previous complete ledger: `../resume-20261213/CHECKPOINT.md`. Takeover comment: https://github.com/nazozero/nazo-state/pull/158#issuecomment-7667473000.

## Admission candidate stage

- Candidate `15d4c566a302dc2d9bca11f08c1e67ed78d1d09b`, crates `6cfe7d2b37906e1def67dda3ab55fcdb302ac47a`, original src `a4387d5361a698272c43b8545a69048b13a14a55`. Relative to PR e711, only pause.rs and four semantic controls differ. Lua worker/queue are restored to PR. No H changes.
- Default 268/268 and minimal 113/113 library tests passed. Atomic source model 24 cases/2,096 states passed with both negative controls failing. Full scope and non-proof limits: ADMISSION_REVIEW.md and admission-receipt.json.
- Producer `49078800276` builds the actual default candidate; it was running at 06:56 UTC. Candidate CI `49078800271` was still queued then. Neither is counted as successful.
- Freeze controller: 228 TCP + 144 command API, all six balanced rounds. Extra 48 TCP windows compare candidate/PR and same-ELF after PAUSE/UNPAUSE/EVAL and during active WRITE pause. Original main lacks these controls and is deliberately not an arm of those two cells. Preconditioning is after load-driver warmup, before measurement. All standard TCP main/PR/candidate and command-interface PR/candidate cells remain. Native timing is not repeated if the new default producer confirms exact Native ELF identity; otherwise preparation must fail and its plan must be revised before measurement. The old Native/main failure remains.
- No new product timing has run yet. Local controller-only smoke uses the retained f182 product with its real identity; it is not assigned to the new candidate. Next read actual CI/product completion and then the frozen new panel. PR remains e711, global acceptance still fails.
