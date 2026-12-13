# A continuation 2 — acceptance remains open

Actual update: 2026-12-13 08:56:45 UTC. Scope remains PR #158 related branches only; no new session, main merge, publication, H host use, or H branch writes.

## Latest completed stage and immediate next work

Tracking v1 `598e95e3` / controller `1a6dadc9` is fully measured, HOLD pending a distinct code-generation refinement. `TRACKING_DECISION.md` and `tracking-evidence/` retain 372 correct windows, both 16-pass CI gates, full product identity, all adverse results and byte-for-byte report replay. The original Native ELF is unchanged. Do not re-run this product. Ordinary TCP/main acceptance and the inherited Native variable-write failure remain open.

A's existing `lua-cold` worktree holds the next e711-based source: retain the exact scope ownership protocol, make entry/Drop inline always, and suppress redundant field destruction after the predecessor has been taken back into CURRENT. No unsafe, allocation, added counter or H-owned change. All 23 tracking tests passed locally; the same two new ownership/origin oracles passed on original e711 in the existing `pr158-integration` worktree. Their source/log hashes are in `tracking-drop-tests.json`. The exact candidate now replaces v1 on A and requests an independent default producer and source CI. No new timing has run. v1 evidence is persisted at `ce26e317`. This is a new candidate, not adopted by v1's results. Coordinate at https://github.com/nazozero/nazo-state/pull/158#issuecomment-7669295380.

## Previous product stage

H19 hold and all 534-window evidence are persisted at `ded943d4`; coordination comment is https://github.com/nazozero/nazo-state/pull/158#issuecomment-7668774017. Original e711 table files are restored. The only production change is the already tested tracking Scope entry/exit patch (`df949177` SHA256). Original admission, Lua lifecycle and H-owned diagnostics/observation remain e711. Source `598e95e3` has actual-default producer `49085988940` and CI `49085988951` in progress as of this update. Controller is now frozen in `tracking-measure.py`/`tracking-panel.json`: 228 TCP + 144 commands, with live OPTIN and ON/OFF history controls. The control socket stays in the window ExitStack through measurement. Two controller-only checks on the retained f182 product passed; its identity is explicit in `tracking-controller-smoke.json`, and these are not candidate timings. Native exact ELF identity is a preparation gate. No new candidate timing has run. Wait for source CI completion before advancing the controller ref.

## Latest completed stage

- H19 standalone `23008ea4` is HOLD. Actual-default producer `49081813945` and source/controller CI `49081813961`/`49083231433` completed; both CI have 16 successes/2 skips. Measurement `49083231456`: 180 TCP + 354 API, all correct, steal zero, both reports replayed byte-for-byte. Original small ZIPs, build manifest and exact hashes are in `view-evidence/`. `VIEW_DECISION.md` retains native MGET +5.33% QPS/-4.96% CPU and TCP GET -2.95%, 4 KiB/P64 -4.00%, plus failed global main comparisons. No H bundle adopted; no re-run of this isolated leaf.
- Next isolated local candidate: tracking Hub empty Scope entry/exit, original e711 base, 21 existing tests passed. `TRACKING_SCOPE_REVIEW.md`, patch and source/log receipt persist it. No default product or timing yet. Restore PR table files for this candidate; do not combine it with held H19 or admission changes.
- Referenced side-observation discussion was recovered: preserve accurate counts, RESET and default observable behavior; distinguish sampling/precision changes rather than silently approving them. H `e40fb1e6` remains pending default diagnostic precision and isolated composition. A replayed H J22 two-host data at `40b96b7b`: 215/216 QPS, 216/216 CPU/P99 and 192/216 P99.9 pairs favorable. `H22_REVIEW.json` retains counts, adverse evidence and dependencies. The 8 us condition is not a CPU error bound; up to 1,003 us start difference is reported. Binding/begin dependencies from f075 are not in e711. No default precision change inferred. Coordination: https://github.com/nazozero/nazo-state/pull/158#issuecomment-7668914883.
- PR remains e711. A progress comment https://github.com/nazozero/nazo-state/pull/158#issuecomment-7668448397. Older sections below preserve the stage history.

## Latest decision

- Admission `15d4c566` is HOLD, not integrated. Producer `49078800276` succeeded; source, real default flags, upstream ZIP and four ELF hashes verified. Native ELF is byte-identical to e711, no Native timing repeated. Candidate CI `49078800271` completed 16 successes/2 skips.
- Measurement `49080185347` completed 228 TCP + 144 command API windows, all correct, steal=0. Both reports replayed byte-for-byte; exact small upstream ZIPs and build manifest retained under `admission-evidence/`. See `ADMISSION_DECISION.md`: mixed/no reliable TCP gain, post-control GET -2.93%, 4 KiB/P64 P99 +7.23% with AA +5.93%; no production adoption. Global main regression remains failed. Controller CI `49080185350` still finishing at this checkpoint.
- H J19 `2c2eaf25` is a new two-file value-view candidate. Both parent file blobs equal e711; A's isolated e711 application passed 64 byte_memory tests. `H19_REVIEW.md` records scope and adverse evidence. H `9200bee5` proves batch cross-key time reuse changes access ages: rejected, no new A batch timing. Next restore original PR admission and build/test only the independent value-view leaf on A's branch. Do not import f0755bc4.
- PR still e711; only A and H continue. Last coordination: https://github.com/nazozero/nazo-state/pull/158#issuecomment-7668058543. Earlier sections below are the historical stage record, not the current pending status.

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

## Independent H19 product stage

Original e711 admission restored; held source-summary test module removed from the product. Only the two H19 table files differ from e711 under src/crates, and match the 64-test frozen receipt. Original eager Lua worker, queue, observation counters and storage accounting remain e711. This commit triggers a new actual-default producer on A's existing Actions lane. No measurements have been launched for this isolated composition; do not reuse H's f075 composite percentages as its result.

Product `23008ea4` started default producer `49081813945` and CI `49081813961`. Controller freezes 180 TCP + 354 API windows from the prior complete panel, replacing only candidate identity and driver path. Core source now changes, so Native is included; original main sampled driver is linked from the retained default libraries with the identical driver source/flags before timing. No new workload window has run. Do not repeat the unchanged Lua worker/resource experiment. Wait for source CI before advancing the A controller ref.

## Scope ownership refinement product

Source `9366581f`, src `a4387d53`, crates `3167eee1`. Producer `49089967796`; source CI `49089967773`. Frozen controller `tracking-drop-measure.py` changes only expected source identity from the previously exercised v1 controller. Its 228 TCP + 144 command windows, balanced orders, active/retired tracking control socket lifetime, units, reporter and exact-Native-ELF preparation gate are unchanged. Do not use v1 gains as v2 results. Source CI must complete before advancing the controller ref.
