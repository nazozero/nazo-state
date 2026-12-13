# A continuation — unfinished acceptance

Actual update: 2026-12-13 04:31:15 UTC. No main merge, new PR or publication.

## Source / ownership

- main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; original PR `1f146de293fc478e190aad1dd33cf4fe2500e68b`; selected prefix now integrated as PR `e7113e8e0fff408132b3a7f42cb4c810bd3e5b3b`, open/draft. CI49061704261 completed16 selected jobs successfully,2 conditional skipped.
- Stable measured product `f1820c609000e2338d21563efad39aacb31110ed`: src `a4387d5361a698272c43b8545a69048b13a14a55`, crates `0e2f5a79d792839ac2d9ed0a2ff3c9a352840adf`.
- A successor `24300c19aae86bea2a22c99fb9e723d884e3c7fd` is the finishing-admission repair. Test-only fixture follow-up181377 has crates tree `a173ab062fb6e169a6678993f2c1388a76a85377` (b752e153 belongs to24300 before the fixture change). Native route871791 adds a separately reviewed Memory Engine::put permanent-write delegation to H3 native_put; it is NOT yet performance-adopted. Neither production successor is represented by the f182 measurements.
- A owns shared architecture/tracking/admission/integration. H owns observation/access/usage and ordinary hot-path work on exclusive sq6. Never use sq6 or edit H branches. H7664565974 explicitly leaves Engine::put to A.
- Startup ancestors and inherited negative ledger: `44720d51:research/pr158-session-a/continuation-20261212/CHECKPOINT.md`; detailed intermediate recovery at this path in f5b52fb1. Do not merge research histories wholesale.

## Qualified correctness increments

- Tracking a2fd93cd: direct/queued-MULTI registration leases, OFF retirement only without active clients/remembered keys/preparations, preserved generations and live WATCH/Search epochs. `tracking-receipt.json`: common parent2pass/4fail; first candidate19/20 fixture-lifetime failure retained; final21/21.
- `integration-freeze.json`: exact H five-file observation leaves and H3 core `493ae07..5049a249 -- src`; later LRU3384bffb access.rs only. No R4/C or usage-counter research combination.
- `refinement-receipt.json`: original450bfe8f wire6 unknown-MULTI error differences retained; unknown command now reuses existing error metadata without altering known unsupported commands, EXECABORT or publication.
- `wire-verification.json`: f182 default-feature dev ELF2940/2940 real Redis8.12.0 observations, Memory/Write/Sync × RESP2/3. It is not a release timing claim or evidence for later untested products.
- f182 correctness49051992517: all16 selected jobs passed,2 conditional skipped; cfa49055224873 passed. 450 core268passed/2 ignored subprocess entrypoints; service260/260; Commands12/12. Research-only2994 run49057720094 was superseded/cancelled, not failed.
- Finishing guard24300c19: `finishing-receipt.json`. Original malformed PAUSE/UNPAUSE/REPLICAOF/EVAL4/4 clear the shutdown owner's transition; under-control recheck fixes all, service264/264 pass. No new ordinary-command check/latch. Failed SAVE can still resume; no broad R4 lifecycle graft. Branch CI49058227223:15 selected jobs passed; minimal failed because the test encoder was feature-gated. Test-only follow-up18137706cdd54e421bd93990824fe7fddc9f59ed uses universal RESP bulk encoding and minimal2/2 passes.
- Native routing: `native-route-receipt.json`. Search-capable permanent Memory writes share NativeBackend::native_put; absent-service Search capability still uses catalog admission. Initial full lib263/264: Sentinel stable-readd connection count9 vs8, in a harness that never calls Memory::put. Same ELF targeted retry1/1 and serial full264/264; no assertion/source weakened. Exact reconnect cause remains unknown; preserve the failure and require independent CI. Independent871 CI49060385003 finished16 selected successes,2 conditional skips. Performance HOLD.

## Actual default builds

- Producer49051992513: unmodified O3/ThinLTO/CGU1/debug1, Rust1.100.0. Parent/candidate all nine service defaults; main its original defaults. Actual rustc/profile/feature/source/ELF receipts checked.
- Immutable original artifacts: main16648794602, parent16650542721, candidate16650213751; local `/workspace/scratch/8f3173c757d2/default-release/{main,parent,candidate}`. Failed49050412607 collector and earlier local release SIGKILL remain separate failures, no fallback profile.
- Correct per-call sampled driver source hash e12e52a57dfc48ad547f6d8f49fc9c5a9fb596045ff6b0bc8cc4913a9cabbc20. Relink49055224903 parent16650933322/candidate16650834383 verified against original manifests/rlibs. Local partial parent link retained as `parent-incomplete-local-link`; cause of vanished session9666 unknown.
- Candidate871 producer49060384983 directly links that identical sampled driver; parent e711 producer49061802480 uses the same builder. New parent producer builds only the actual PR head e7113e8e, whose src/crates trees exactly match181377; the production difference to871 remains solely7 lines in Memory::put. Candidate actual release completed; artifact16653974491, server5a92af1f, BuildIDdc38ad11. Initial optional profile completed GET only and failed SET final-state validation because count50000 was a half schedule; deterministic original/candidate controls80fail/160pass confirm the driver oracle cause. profile-49060384983 retains original failure and normalized reports. Follow-up fixes count51200 and reuses the ELF; formal acceptance already uses whole schedules. Profile figures are never acceptance timing.

## Completed integration measurements

- Local original180 TCP windows: all operations correct, but AA QPS offsets8.48/4.04/15.71/2.51/15.86/46.08%; NOT QUALIFIED. `tcp-unstable/` retains all windows/negatives. Original `tcp-plan.json` and raw SHA5cadfb78d24cb469a2c9e6ae21d5b72a32bc63e606c2d61bf46807e3ecbd57dc. No local embedded timing was run on that failed host.
- Stable independent CI49057720154 completed TCP180 + API354. Full plans/raw/reports: `ci-49057720154/{tcp,embedded}`. TCP artifact16652254362 (zip b79d48c37bbf7025c675f7c60db5351107307a9ca1ca2827d0febdde0e60eed1); API16653050118 (zip d0d122dee2661e242d707da4baecbb44293c9f0820c93c321fec46dbfd0bbffa). Raw TCP472055d40f24cd823f46280dd74016c1417de898665317f7b3f6ea116fc6a8cd; API d9698c96f43c0b731b64f4b29020405394011b95ae77c8dadf42d062863ddb79.
- Six balanced randomized rounds, same-parent-ELF AA. TCP2server+2client CPUs; API4 CPUs. No compiler during measurement. TCP AA QPS−0.59..+0.87%, steal0; API−2.15..+3.99%, steal1tick on the old controller's first2 CPUs only (it omitted the other2 API CPUs). New windows fix/report the full4 CPU scope; old ratios/AA/negatives remain retained. No cross-host pooling. TCP P99 is complete pipeline; API P99 one complete call per16, rotating position, timer included. PSS sampled before/after, not peak. Core uses full server feature union; standalone core defaults and Write/Sync performance are not implied.
- f182 vs originalPR: Native4 fixed SET+130.21% QPS/−55.79% CPU; Commands4 GET/SET/MGET/mix QPS+6.27/+51.25/+101.63/+20.07%; TCP SET+11.20%/−9.43% CPU. Other TCP deltas−1.47..+1.22%, no API-to-TCP transfer.
- Still FAILS overall target vs main: TCP16/P16 GET/SET/MGET/mix QPS−39.87/−43.14/−39.58/−41.61%, CPU+64.97/+77.59/+65.38/+70.12%; TCP4KiB/P64−24.52%. Native4 variable64↔65B SET−62.13% QPS/+174.70% CPU; Native1 fixed SET−10.17%; Native4 MGET−7.65%. All adverse tails/memory/signs are in full reports, not dropped.

## Decisions / next

- H3481376b narrower CPU clock REJECT:72/72 CPU increases, twelve medians+5.6..8.7%; H old Probe/INFO evidence not automatically f182 gains. H new telemetry branch starts f182 and retains exact CPU origin, live counts, nesting/unwind and RESET.
- R4/C wholesale, H4/H5/J6/J8/tally, NativeN and global3737 remain HOLD/rejected per original evidence. Old parser-boundary Activity retention is invalid. ad6860c3 sticky admission summary HOLD. New H3 route conditions do not erase old NativeN failures.
- Finish871 candidate and e711 PR-parent actual release builds; next measurement workflow waits for both before allocating fresh hosts. native-route-panel.json fixes the three sources and unchanged 180TCP+354API panel. Keep all AA/AB results. Use shared-path sampling to identify the residual TCP cost while H owns its diagnostic/usage experiments. Qualified prefix is now in#158: tracking2aca278c, H3/H leaves c4126070, MULTI a66c997c, finishing e7113e8e. No research workflows/history or new routing candidate imported. Continue coordinating only qualified H leaves and further accepted products into#158. Do not claim final acceptance yet.
- Latest coordination7664423123/7664578155/7664709126/7664774290/7665121609; inherited comments referenced by earlier checkpoints. Every new collaboration comment carries A identity and clock-tool actual UTC.

## Latest decision / recoverable next step

- `native-route-decision.json` and `ci-49062177284/`:180TCP+354API verified, no meaningful871 routing benefit; HOLD, do not integrate. Actual PR e711 remains. Native unchanged ELF nevertheless flagged1-caller SET−5.56%/CPU+5.88%; retain as measurement counterexample. Both hosts steal0, API full4CPU scope. e711/main TCP16/P16 still−36.87..−41.02%; final acceptance fails.
- `profile-49062893835/`:candidateSET/MGET/mix all complete; mainGET data retained but shutdown controller failed because oldmain does not support SHUTDOWN. Independent unchangedELF returned-ERR unknown command. Offline report workflow decodes retained samples, never reruns traffic.
- A uncommitted Lua cold factory experiment preserves existing Source/task worker body and bindingCPU mask, serializes only first thread creation with existing Shutdown.active. No terminal script state imported fromR4; failedSAVE remains resumable. New lifecycle/affinity/failure/view-lock oracles compiling locally; NOT adopted, no timing claim. Before freezing it, remove871 routing so its production parent is e711. H7665577951 remains independent; no use ofsq6.
- Latest collaboration7665633785 (A04:06:51UTC). Continue Lua targeted verification, inspect qualified H leaves, reduce remaining shared-path costs and run integrated actual-default acceptance. Do not stop at this checkpoint.

## Lua candidate freeze

- `lua-cold-receipt.json`: final production base e711;871 routing removed. Worker9/9, lifecycle3/3, final full service271/271; same original Source panic/task cleanup oracles retained. Only six Lua/lifecycle production/test files differ fromPR. Factory error timing and unchanged async started-worker drop are explicit in receipt.
- New builder creates this candidate only with actual default O3/ThinLTO/CGU1/debug1. Parent e711 artifact16654503159 and main16648794602 remain immutable controls. No new profiling traffic. Next fixed panel will include actual ELF cold/warm thread+affinity+EVAL+shutdown resource oracle `lua-resource.py`; candidate not yet adopted.
- Offline reports49065452953 artifact16655478725 decoded5 retained data files without traffic.0x99a maps to[vdso], exact symbol unassigned; kernel addresses unresolved offline, original host-symbol reports retained.

## Per-reactor Lua queue increment

- `lua-queue-receipt.json`:271/271 service tests pass with queue lazy allocation/polling. Production delta from7abb is onlyreactor.rs (three sites). Before firstLua, no Arc queue allocation or emptyMutex take; after use existingqueue lifecycle preserved.
-7abb actualdefault producer49066136864 and correctness49066136889 retain thread-only evidence. New combined producer follows; final TCP plan will include main/e711/thread-only/combined plus sameELFAA, and unchanged354API windows. No ordinary-core/H ownership change. Latest coordination7665819054/7665849857.

## Frozen combined Lua acceptance plan

- Combined candidate f7818ce4bdb453eb0a7aa0576880b8e099680a49, srca438/cratese7e4f3caa49de994c5eff293b97ad7d8689b276f; producer49066864962 and source correctness49066864977. Thread-only7abb producer49066136864 remains separate; PR e711 unchanged.
- `lua-cold-panel.json`:216TCP+354API, six balanced rounds with same-parent-ELFAA. TCP includes exact7abb ablation in the same windows, never adds independent gains. Added six-process actualELF resource/lifecycle oracle (parent/thread-only/combined, then reverse), no throughput claim from resource samples. Controller synthetic shape/order/all-equal comparison checks passed separately; these are not product results.
- Next collect all producer manifests/ELFs, correctness and570 actual windows plus resource receipt. Keep all signs/AA/PSS and startup-failure timing tradeoffs before deciding PR adoption. No H source changes or sq6 use.
