# Session D — persistent continuation checkpoint

Updated: 2026-12-11 17:57 UTC (2026-12-12 01:57 CST). **A integrates; D never merges or updates PR head.** The enclosing published results commit is the current saved result SHA.

## Current immutable objects

| Object | SHA / state |
|---|---|
| main | `6b95449d493b72690265a5ec23ec0c7dcad1bf8e` |
| PR #158 / A | `d34931731a2aeb5585c93c7d323a76c079c8ea8c`, open/draft, checked 17:42 |
| D on-demand production base | `7b434a55b2d6718453ed5857234efed7c9eda8cb` |
| Common public oracle (production exactly 7b) | `f7ca67585c30881278bb97f2153fb146707bac0a` |
| D on-demand candidate | **`c75287c813c0bd89055128c993192cf76de910c5`**, tree `51d8cd635cafd775f97609b33b158a21bdb2473c` |
| Actual frozen demand study | **`7e98d1d499cf23cafb4a4dce5ac444403b744f27`**, tree `653aa1efce9faac6f3ee02dad00109a9cbda3939` |
| Independent artifact audit tools | `86f8a3e51d7529a281a29c55e40c126b8b061ab1` (private audit actually ran its parent `ae76b6e73cf28248b086f572e0ce979097645d37`) |

Native worktrees under `/workspace/scratch/62d50354bee5`: `d-results`, `demand-study`, `demand-maint`, `on-demand-candidate`, `evidence-audit-ci`, `cache-study`. All are independent D branches. Do not reset the primary source, rebase the frozen pair, or absorb A/F/G changes into an active study.

## Priority 1 — on-demand performance is running, not accepted yet

**Original run `48839008374`** on branch `research/pr158-session-d-demand-study-20261211`: actual private receipt gate, full source-manifest/control steps and immutable refs fetch passed; native build/public contracts/AA→AB wrapper remains in progress. Do not infer cells from the wrapper status. Original uncompleted-job log endpoint returned 404; do not repeatedly request it. Final results must be read and independently checked.

Frozen protocol canonical SHA256: `36d61da03bdc14f3827687b8d34282173dbc319417ca6b4a49e282bf813a8cfd`. Full protocol and driver are in the study commit. `on-demand-study/frozen-study.json` and `publication-checkpoint.json` preserve current identity plus five native→remote same-tree checkpoint mappings.

- Native A default O3 / ThinLTO / debug=1 / CGU=1 and complete features must be established from actual compiler records; old off/CGU128 studies do not substitute.
- 54 cases: C18 cold first business ACK, S24 steady, I12 first/hot activation; embedded/TCP × Memory/Write/Sync. C/I 24 balanced pairs, S6 pairs with 5s AND 10k. I has 30k scheduled GETs over three fixed 2s windows; all arrivals, late/spill and first/hot events retained. No cold P99.
- **All 1,728 AA cells** and every pooled plus both execution-order-stratum median gate must pass before any of 1,728 AB cells. Whole observed guest `(package,core)` groups are partitioned; at least two groups or preflight failure. Raw sysfs text/bytes/hash are retained; no cloud-host physical-exclusivity claim.
- Actual identities bind to builds; AB validation re-audits AA in the same invocation. Whole child-family CPU and inner decomposition are never added together. Within-panel child ledger must be continuous. Constructor/spawn→business ACK and all observation/close/reopen costs remain charged.
- Prospective budgets: case180s, soft270min, workflow300min. No sample cuts, selective retries, AA subtraction or threshold changes. Original unrelated completion/cache protocols remain unchanged.
- Final light controls: analyzer134 + runner43 passed, 210 input hashes unchanged. They are tool controls, not product/performance execution.

**Ordinary run `48839008508`:** correctness failed only Clippy `chunks_exact_to_as_chunks` in FUNCTION LIST property pairs (`demand.rs:133`); release still building at last observation. Original decoded log 129384B / SHA `8a0068d72c7c3472078770331689331e2f13ed4641bafba80ca9bba199e11da0` retained. No actual Rust borrow/API compile error was observed. The original dedicated study continues untouched.

Pure lint maintenance **`3d9b7bc20d9a9f5ebe1b98c4da3f7c25853806c2`**, tree `5dad3ba6d2a4eedfdd03e3699d720514bbcc1c1c`, separate branch `research/pr158-session-d-demand-maint-20261211`; ordinary **`48841034454` queued**. Only the iterator changes to `as_chunks::<2>().0.iter()`; existing even-length/duplicate/missing checks remain. No new performance run or relabeling of the original driver.

## On-demand correctness — CLOSED

Candidate c752 dedicated `48827854234` success; ordinary `48827854224` **16 success, 2 skipped, 0 failure**. Common f7 ordinary `48822708824` likewise complete. Independent original-artifact audit **`48836224319`: 857 checks, 0 findings, 567 native Git inputs, 11 normal exacts, one precise 98-byte STOPPED counterfactual**. Restore order/manifest/clean verified; two actual 335MB ELF bodies and original ZIP independently hashed on an isolated runner. Local only fetched a 15,515B small evidence package. Runtime rlib bodies were absent; Cargo reuse/config identity is the limit.

- Producer receipt SHA: `feb44f2c01d0d6fb1949f7381dc7dc61c027fce853d14a07e6b9c33949b95fba`.
- Independent receipt SHA: `1959091c0b4ca6e78017b5ff1d072a9503cd043b1b1d472901f13b2bf507fd4f`.
- Original artifact `16548156600`, 121956212B / SHA `bf18f0e8935b0bfa19b1223f16fc963e04b2e1848bbccfea9c5464bf914c2515`.
- Full reports, exact scope, both ELF hashes and unchanged small raw artifacts: **`on-demand-audit/c752-native-gate/`**.

Six production files retain install/EngineSource/View/runtime/native/WAL contracts. Existing Arc<E> is privately erased only at worker entry; factory has WeakWaiters; channel/thread/context begin on first successful dispatch; four busy/config/random Arcs are lazy. Sender publication releases the extra factory source lease. Pre-sender startup failure may retry; worker panic does not silently restart. Reactor completion Arc/empty polling starts only after use. Inline owner growth, hot OnceLock reads and first-call costs remain actual tradeoffs to measure.

A approvals: 7626614504 / 7626924456 / 7627258331. `Shutdown::with_start` only holds existing active mutex across STOPPED check/spawn/sender publication; task send happens after release. No native/follower call, join or reverse active-lock edge inside. Do not reject WAITING/FINISHING: actual SAVE failure recovery test resumes first Lua on the same source. Deterministic stopped-before-dispatch and SAVE-failure recovery are proven; arbitrary overlap, active-worker and whole-serve teardown remain A's scope. A's irreversible exit work and global 7b default Write/Large regressions (7629074146) are not claimed solved by D.

Original e97 dedicated `48827077069` failed E0499 before any ELF/positive/negative; old evidence remains in `on-demand-audit/e97-compile-failure/`. c752 moves `factory.as_mut()` inside the closure; public gates/semantics unchanged. Do not erase the original failure or call the tiny Rust1.100.1 capture probe product validation.

## Priority 2 — cache result independently auditing

Pure leaf `f53b5e707364a9604fe66acdcb6dd2fc0e25a54f`; common `4d6bb451020e2b528fca8f189ef9521b7769dbc0` → candidate `8124bbfc6b86cfdf2805830d7426dea6e433e506`. Safe bounded O(1) exact LRU, no unsafe/dependencies; all inherited pin/500-boundary/order/FLUSH semantics retained. Standalone million-transition/20k-pin-churn controls and public E/T×RESP2/3×Memory/Write/Sync oracle passed earlier; layout savings are not whole-RSS claims.

Corrected study **`8296a96a765ca69299c813faebf34803cc509bbe` / run `48822051283`** now completed/success; ordinary `48822051393` success. Artifact **`16550469184`**, `public-cache-full-feature-lifecycle`, 147954394B / SHA **`88cb4354d19060352ec12dee69d09eb595194b166c62ca5b3561fb5d15cea6b6`**, created17:32:39UTC. **Manifest not yet read.** Original runner permits all-AA-failed→inconclusive/noAB with green workflow; do not presume AB or improvement.

Frozen old protocol:32 cases,6 pairs,5s AND10k,384AA before384AB; actual old full features O3/off/debug0/CGU128. Original b73 run `48820428838` stopped at driver E0505, zero oracle/AA/AB; raw failure retained. 8296 only fixes sequential connection→runtime→store drops.

Independent source reader `cache_source.py` (checkpoint agent) and independent stdlib metric reader `cache_metrics.py` (completion agent) are preparing a shared isolated job: one original ZIP, both readers run even if the other fails, final gate requires both real outcomes and verified receipts. Metric reader33 light controls / source5 controls passed before real data. Preserve AA-only inconclusive as a legitimate outcome; all six pairs, whole lifecycle, per-kind <10k tails and adverse cells remain. No local big download or product rerun. Root reviews and publishes after exact source freeze.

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
- Live agents: lua_engine_review monitors original demand+maintenance and bounded EVAL stdlib/callback source-cost study; d_checkpoint_review owns cache source/ELF/public evidence; completion_study owns independent cache metrics. Root owns results/checkpoints, final review and PR coordination.
- Static follow-up: current native with_engine only borrows store/group/bool; it does not itself pin a native snapshot/epoch or do I/O. A source Arc still retains store ownership while worker lives. Do not conflate the two. Opcode profiling is feature-gated; no measured profiling claim. Existing FrozenProto/VM-pool/ReplySink hypotheses remain HOLD without actual semantics and end-to-end evidence.

**Next:** publish the joint frozen cache auditor; read original outcome and all adverse cells; monitor original demand without altering/retrying it; independently audit resulting actual build/public gates/AA/AB or partial failure; iterate only against concrete evidence; deliver accepted leaves/scopes/negatives to A. Do not final while mandatory studies are merely running or prepared.
