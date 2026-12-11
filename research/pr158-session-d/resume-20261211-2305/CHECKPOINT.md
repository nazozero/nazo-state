# Session D — persistent continuation checkpoint

Updated: 2026-12-11 18:26 UTC (2026-12-12 02:26 Asia/Shanghai). **A integrates; D never merges or updates PR head.** The enclosing published results commit is the current saved result SHA.

## Current immutable objects

| Object | SHA / state |
|---|---|
| main | `6b95449d493b72690265a5ec23ec0c7dcad1bf8e` |
| PR #158 / A | `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`, open/draft, checked 18:26; native fetch verified; since d349 the inspected production diff is Memory/HLL, not D Lua files |
| D on-demand production base | `7b434a55b2d6718453ed5857234efed7c9eda8cb` |
| Common public oracle (production exactly 7b) | `f7ca67585c30881278bb97f2153fb146707bac0a` |
| D on-demand candidate | **`c75287c813c0bd89055128c993192cf76de910c5`**, tree `51d8cd635cafd775f97609b33b158a21bdb2473c` |
| Actual frozen demand study | **`7e98d1d499cf23cafb4a4dce5ac444403b744f27`**, tree `653aa1efce9faac6f3ee02dad00109a9cbda3939` |
| Independent artifact audit tools | `3ed5dfba018649a36a9e7429c6ec576de583d913` (cache actual dual audit); prior 86f8 completion and ae76 private audits retain their original identities |

Native worktrees under `/workspace/scratch/62d50354bee5`: `d-results`, `demand-study`, `demand-maint`, `on-demand-candidate`, `evidence-audit-ci`, `cache-study`. All are independent D branches. Do not reset the primary source, rebase the frozen pair, or absorb A/F/G changes into an active study.

## Priority 1 — original on-demand study failed at AA entry; inspect actual evidence before maintenance

**Original run `48839008374` / job `150173507045` completed/failure.** The actual log advances through both arms' native cargo build, driver link, two public exact invocations and source-manifest-after, then starts `demand-aa-panel` at 18:19:56 and records partial at 18:19:57. This is not a Rust compile failure. The first planned cell is cold Embedded Memory PING, so elapsed time does not establish zero business ACKs. Actual complete/partial cell counts and root cause await the original inner stderr/row/driver outputs.

Original artifact **`16555642139`**, 545493354B / SHA256 **`97b70c83dc6267452716157bbf935b303e826b9f10c95d99dbb2953f2929c365`**. Original decoded log **44587B / SHA `2580cd4370d58194f3239ada9e9476015a737736022eb686461b4e09c8e49ddc`** and explicit unknown-count boundary are in `on-demand-study/first-failure-48839008374/`. No retries, product changes, admitted AA/AB claims or source rebasing. Isolated direct-original-ZIP inspector `29b69a7a861e9f5fc8074344740829c8634491b2` / run `48847522485` is queued; all members will be stream-hashed, only original diagnostic files selected. Six malformed/valid-evidence controls passed; no product execution. No 545MB local download under the shared disk/lock constraint.

The frozen experiment remains the acceptance target; the following is its protocol, not completed evidence:

Frozen protocol canonical SHA256: `36d61da03bdc14f3827687b8d34282173dbc319417ca6b4a49e282bf813a8cfd`. Full protocol and driver are in the study commit. `on-demand-study/frozen-study.json` and `publication-checkpoint.json` preserve current identity plus five native→remote same-tree checkpoint mappings.

- Native A default O3 / ThinLTO / debug=1 / CGU=1 and complete features must be established from actual compiler records; old off/CGU128 studies do not substitute.
- 54 cases: C18 cold first business ACK, S24 steady, I12 first/hot activation; embedded/TCP × Memory/Write/Sync. C/I 24 balanced pairs, S6 pairs with 5s AND 10k. I has 30k scheduled GETs over three fixed 2s windows; all arrivals, late/spill and first/hot events retained. No cold P99.
- **All 1,728 AA cells** and every pooled plus both execution-order-stratum median gate must pass before any of 1,728 AB cells. Whole observed guest `(package,core)` groups are partitioned; at least two groups or preflight failure. Raw sysfs text/bytes/hash are retained; no cloud-host physical-exclusivity claim.
- Actual identities bind to builds; AB validation re-audits AA in the same invocation. Whole child-family CPU and inner decomposition are never added together. Within-panel child ledger must be continuous. Constructor/spawn→business ACK and all observation/close/reopen costs remain charged.
- Prospective budgets: case180s, soft270min, workflow300min. No sample cuts, selective retries, AA subtraction or threshold changes. Original unrelated completion/cache protocols remain unchanged.
- Final light controls: analyzer134 + runner43 passed, 210 input hashes unchanged. They are tool controls, not product/performance execution.

**Ordinary run `48839008508`:** correctness failed only Clippy `chunks_exact_to_as_chunks` in FUNCTION LIST property pairs (`demand.rs:133`); release-correctness later completed/success; the original run remains failed (1 success, 1 Clippy failure, 2 skipped). Original decoded log 129384B / SHA `8a0068d72c7c3472078770331689331e2f13ed4641bafba80ca9bba199e11da0` retained. No actual Rust borrow/API compile error was observed. The original dedicated study continues untouched.

Pure lint maintenance **`3d9b7bc20d9a9f5ebe1b98c4da3f7c25853806c2`**, tree `5dad3ba6d2a4eedfdd03e3699d720514bbcc1c1c`, separate branch `research/pr158-session-d-demand-maint-20261211`; ordinary **`48841034454` completed/success**, actual fixed-four-job workflow: 2 success (correctness/release-correctness), 2 conditional skipped; not the later A matrix. Exact observed receipt is `on-demand-study/maintenance-ci-observation.json`. Only the iterator changes to `as_chunks::<2>().0.iter()`; existing even-length/duplicate/missing checks remain. No new performance run or relabeling of the original driver.

## On-demand correctness — CLOSED

Candidate c752 dedicated `48827854234` success; ordinary `48827854224` **16 success, 2 skipped, 0 failure**. Common f7 ordinary `48822708824` likewise complete. Independent original-artifact audit **`48836224319`: 857 checks, 0 findings, 567 native Git inputs, 11 normal exacts, one precise 98-byte STOPPED counterfactual**. Restore order/manifest/clean verified; two actual 335MB ELF bodies and original ZIP independently hashed on an isolated runner. Local only fetched a 15,515B small evidence package. Runtime rlib bodies were absent; Cargo reuse/config identity is the limit.

- Producer receipt SHA: `feb44f2c01d0d6fb1949f7381dc7dc61c027fce853d14a07e6b9c33949b95fba`.
- Independent receipt SHA: `1959091c0b4ca6e78017b5ff1d072a9503cd043b1b1d472901f13b2bf507fd4f`.
- Original artifact `16548156600`, 121956212B / SHA `bf18f0e8935b0bfa19b1223f16fc963e04b2e1848bbccfea9c5464bf914c2515`.
- Full reports, exact scope, both ELF hashes and unchanged small raw artifacts: **`on-demand-audit/c752-native-gate/`**.

Six production files retain install/EngineSource/View/runtime/native/WAL contracts. Existing Arc<E> is privately erased only at worker entry; factory has WeakWaiters; channel/thread/context begin on first successful dispatch; four busy/config/random Arcs are lazy. Sender publication releases the extra factory source lease. Pre-sender startup failure may retry; worker panic does not silently restart. Reactor completion Arc/empty polling starts only after use. Inline owner growth, hot OnceLock reads and first-call costs remain actual tradeoffs to measure.

A approvals: 7626614504 / 7626924456 / 7627258331. `Shutdown::with_start` only holds existing active mutex across STOPPED check/spawn/sender publication; task send happens after release. No native/follower call, join or reverse active-lock edge inside. Do not reject WAITING/FINISHING: actual SAVE failure recovery test resumes first Lua on the same source. Deterministic stopped-before-dispatch and SAVE-failure recovery are proven; arbitrary overlap, active-worker and whole-serve teardown remain A's scope. A's irreversible exit work and global 7b default Write/Large regressions (7629074146) are not claimed solved by D.

Original e97 dedicated `48827077069` failed E0499 before any ELF/positive/negative; old evidence remains in `on-demand-audit/e97-compile-failure/`. c752 moves `factory.as_mut()` inside the closure; public gates/semantics unchanged. Do not erase the original failure or call the tiny Rust1.100.1 capture probe product validation.

## Cache full lifecycle — evidence CLOSED; frozen candidate not approved for general performance adoption

Pure leaf `f53b5e707364a9604fe66acdcb6dd2fc0e25a54f`; common `4d6bb451020e2b528fca8f189ef9521b7769dbc0` → candidate `8124bbfc6b86cfdf2805830d7426dea6e433e506`. Safe bounded O(1) exact LRU, no unsafe/dependencies; inherited pin/500-boundary/order/FLUSH semantics retained. Million-transition/20k-pin-churn and actual public E/T×RESP2/3×Memory/Write/Sync gates passed. Layout savings alone are not process-memory or performance gains.

Corrected study **`8296a96a765ca69299c813faebf34803cc509bbe` / run `48822051283`** actually complete **384AA → 384AB**, all original AA gates passed. Original artifact **`16550469184`**, 147954394B / SHA **`88cb4354d19060352ec12dee69d09eb595194b166c62ca5b3561fb5d15cea6b6`**. Independent dual audit **`48845204374`** at `3ed5dfba…` succeeded: source **12075 checks/0 findings**, metrics **38104560/0 findings**, same original manifest SHA **`cb1c3229ee1df27ef36aa445af6fc2b0840e5ee4cd4f7d7d48b4635d318f286a`**. Both readers were frozen before reading actual data; source5/metrics33 controls passed. No reader correction or product rerun was needed.

Six retained native server/driver/startup ELF bodies were independently rehashed with the complete original ZIP. All 768 actual driver JSON/command outputs bound; 4 actual public exacts; per panel 48 Embedded durable normal reopens +48 TCP durable normal reopens +192 TCP normal closes. Oracle ELF and rlib bodies were absent, so their recorded hashes are not independently body-verified. Normal reopen is not crash/power-loss validation. Raw receipts/index and locations: **`cache-performance-audit/`**.

Initial complete numerical interpretation (all adverse cells retained): 21/32 throughput medians negative; 10 cases slower in all6 pairs, no case faster in all6. Embedded Memory unused-Lua GET **−4.82% T / +5.06% CPU/public command**; warmed-COMMAND GET **−4.40%/+4.60%**; unique EVAL Embedded Memory/Write **−1.98%/−1.91%**, TCP Memory **−1.70%**, all6 pairs slower. TCP Write mixed **−2.87% T / +2.02% measured total CPU / +5.19% P99**, all6 slower. Do not causally attribute a path that never executes Lua to LRU operations, or ignore this whole-build regression. Most cache-hit deltas are within ±1%.

Memory counterexample: every one of192 AB pair measurement buffers has the same allocated capacity, but slower Embedded GET writes 194k–265k fewer 16-byte samples (roughly3.0–4.1MiB less touched observation data). Its ~3.3MiB lower PSS is not proof of lower cache memory; no estimated subtraction is used. The full32/phase/capacity/history report is being finalized from the unchanged independent small package. Post-hoc AA order strata describe sensitivity; old gates are not changed. This old full-feature O3/off/debug0/CGU128 study does not establish results on A-native ThinLTO/CGU1.

Original b73 run `48820428838` stopped at E0505 before any public oracle or AA/AB; its failure remains. 8296 only fixes sequential connection→runtime→store drops. Do not revive a closed experiment to erase negative results.

## Closed studies — inherit, do not repeat

| Study | Conclusion / evidence |
|---|---|
| EVALSHA identity c390→2afc | **Do not adopt**. Embedded read128 −3.529% T/+3.661% CPU; RO128 −3.157/+3.193; RO512 −6.251/+6.726. Independent10233 source/build +914540 metric checks.192/240AB windows<10k;16 normal recovery flows. `evalsha-audit/` contains full20-case report and original reader failures; original ELF bodies absent. |
| Completion count e87→d5d | Original study9a43/run48813408572 complete:720main+144concurrent windows,144cold observations; original pooled AA gates passed. **HOLD performance adoption**: TCP Memory GET apparent+9.767% only3/6 faster; same-ELF AA second execution wins6/6, pooled1.005611 still passes. All3 TCP GET modes have order sensitivity; no cause proven, no old-gate rewrite. Embedded FCALL1–2% differences are frozen-build observations, not TCP reactor direct effects. Full30/6/6tables and11849651 metric checks in `completion-performance-audit/metrics/`. |
| Completion source/ELF | **CLOSED run48837758987:7282 checks/0failures**, 6actual performanceELFs+originalZIP rehashed isolated;4actual public exacts;16common files nativeGit/AST. Both AA driver and server actually parent. Perpanel120Embedded main normalreopens,120TCP main explicitly no reopen,72concurrent closes+48durable reopens. `completion-performance-audit/source/`. Original4oracleELF/rlib bodies absent. Initial strict-argv reader failure receipt retained; initial reader source was not snapshotted and must not be invented. |
| Completion real owner batch2 | **CLOSED** bf7 oracle→4d0983a11b13c712d1c150a6ba04c980fc81a741; dedicated48824654121 andordinary48824654067 success.278checks/0errors, actual65MB ELF,12raw events actual pending2→take[2,3]→1→0. One Memory scheduling case; no new persistence/performance claim. `completion-owner-audit/` portable auditor and original parser failure preserved. |
| Earlier inherited D | TTL724e already integrated; eager worker correctness/compile0600, bootstrap1f3/count-onlyhookf4 keep their measured scopes. Old lazy/AtomicBool-ready and host-cleanup tradeoff HOLD; warmed COMMAND erased the old general metadata RSS claim. `architecture/ENGINE_COST_REVIEW.md` preserves cache/GC/VM/bridge/lock hypotheses and counterexamples. |

## Environment / ownership / next actions

- Shared heavy.lock remained busy. D did not bypass it for local builds, benchmarks or large archive/ELF scanning. Independent artifact checks run isolated with native Git fixed refs and direct original artifact transfer; no product rerun or workspace archive migration. Local gets small hash-verified receipts. Shared20GB disk had ~1GiB free at17:50; no other-session/toolchain deletion or reduced experiment scale.
- Native push lacks credentials. Publication uses native commits, direct changed UTF8 blobs between exec/GitHub tools, exact whole-tree equality, leased D refs, then native fetch. Never model-carried archives/base64/chunks. Source manifests are incremental against Git blobs; never freeze a sparse checkout wholesale.
- Live agents: lua_engine_review saved original demand failure and is paused on the independent demand metric reader; d_checkpoint_review prioritizes isolated failure-artifact inspection (full demand source reader checkpointed); completion_study finalizes full cache interpretation. Root owns exact publications, results and PR coordination.
- Static follow-up: current native with_engine only borrows store/group/bool; it does not itself pin a native snapshot/epoch or do I/O. A source Arc still retains store ownership while worker lives. Do not conflate the two. Opcode profiling is feature-gated; no measured profiling claim. Existing FrozenProto/VM-pool/ReplySink hypotheses remain HOLD without actual semantics and end-to-end evidence. `architecture/NEW_VM_ALLOCATION_BOUNDARY.md` confirms bare standard callbacks and pre-sized library rosters already exist; the extra high-level forwarding Rc is only a future diagnostic candidate, not a measured gain or production patch.

**Next:** finish/publish the full cache result without hiding regressions; inspect original demand first failure in isolation, preserve exact source/ELF/sample boundaries, fix only a demonstrated cause, then run the full unchanged acceptance scale on an explicitly identified corrected study (never splice old partial samples). If only collector/validator code is wrong, investigate exact-ELF reuse rather than automatically rebuilding unchanged products. Complete independent actual build/public/AA/AB or legitimate inconclusive audit before final handoff to A. No final while mandatory work is merely running or prepared.
