# Session G hot24 runtime v2 handoff

Updated UTC: 2026-12-11T18:36:28.486767+00:00

## Current state

The runnable study is prepared in `/workspace/scratch/024e410a9d99/nazo-state-g-ts-hot-study`, branch `research/pr158-session-g-ts-hot-study-20261211`, on checked product `0a457b40439fd92f8b18e8275fc6d7bb06031ebc`. Execution remains disabled; no product build, service, benchmark, commit or publication was performed by this preparation task. Root and HLL have both completed the final incremental review without a blocking finding. Their exact-source receipts are `static-review-root-hot-v2.json` (SHA256 `25d4eee86231e85d6a648ef88b5c56ac70452b24fcc8f5078f8f60c83cc1dfd2`) and `static-review-hll-hot-v2.json` (SHA256 `785a6780f5805631d7a2883b9cd2d796f9011920143dd90786a1b4c9cf3c1038`).

`runtime-static-freeze-v2.json` SHA256 **65a7aa0c3c4c79f1aebc6785a24b2c18b138da88caef833be708a3129150e0dd** binds the complete 12-file runtime map. Seven files remain byte-identical to v1, including the README, study controller, measurement contract and source-bound proof. `runtime-v2-diff-index.json` points to the five bounded runtime diffs; v1 source copies, freeze, first checks and both blocking static reviews remain preserved.

## Closed findings

1. Every inner build command inherits the outer stage group. The outer owner kills the group even after its leader exits, covering Cargo/rustc/Git descendants on failure or a global deadline. Pure mocks verify detach flags, already-exited leaders and propagation of an inner timeout; they do not substitute for actual process execution evidence.
2. Each core/library/server compiler receipt now binds the declared active source, exact original Cargo manifest, wrapper cwd within that source worktree, actual target/out-dir and compiler emission to the Cargo-published body. Output directories may use the real `release/build/.../out` layout. Actual retained server bytes must match the compilation proof. No optional body-verification bypass remains.
3. Each store writes original WAL before/after receipts independently, before reopen or semantic assertions. Original magic, size, hash, stat and bound failures remain available if reopening later modifies or rejects a file. These receipts are file observations, not a power-loss test.
4. Untimed single exchanges save attempted requests before I/O and actual Tap response bytes in `finally`; incomplete prefixes remain explicitly incomplete. The unchanged `verify_samples` helper is separately recorded as a sequence of actual requests/responses, including a bit-check or DUMP failure between requests. The timed route and inherited drivers are unchanged.

Root additionally authorized an execution-path fix: the hot workflow accepts only the exact research branch push, as well as an explicitly requested dispatch. Its first execution gate still requires the enabled authorization and two matching review receipts. Ordinary `ci.yml` adds only an ignore for push on that same research branch; its before/after hashes and two-line diff are bound in `runtime-v2-activation-workflow.json` SHA256 **d24e93657427a067f5200c2813735e2a722fdff117d7a04ec01de72972e66df6**. No other CI trigger/job or product prerequisite changes.

## Verification and boundary

The first new pure check passed **345 assertions**. The final source-aware preparation check also passed 345 assertions and both exact product arms' 12-path source proof. The original manifest checker passed **2,711 files, zero failures**; all original metadata and 2,697 unrelated old entries were retained, with only the explicitly authorized old CI entry refreshed. Logs and receipts are in `runtime-v2-preflight.*` and `runtime-v2-manifest-check.*`.

The 24 cells, six balanced AA/AB pairs, budgets, command denominators, thresholds and failure/unknown policy are unchanged. `common.metrics` and `common.comparison` are independently compared byte-for-byte with v1. The cold proposal remains a separate disabled facet. Preparation, prior caller-only resources and ordinary correctness do not establish hot performance or all-thread/physical-memory acceptance.

## Next action

Both final review bodies now accept the complete runtime map and separately bind the exact ordinary-CI activation change. Only root may activate `authorization.json`, refresh its declared manifest entry, and publish the reviewed prepared/activated commit sequence. Root is also evaluating the separately frozen all-thread outer auditor result. This preparation task will not launch or accept a candidate based on static or synthetic evidence.

Final-review checkpoint UTC: 2026-12-11T18:41:11.822496+00:00
