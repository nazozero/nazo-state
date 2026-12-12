# A: typed Lua/lifecycle joined to current Task retirement

- HOLD: R3 exposed the same old Lua fixture ownership race in without-Search and without-Replication. The test-only R4 correction and three adjoining initialization/publication controls passed their fresh without-Search gate; full CI remains required. Production remains unchanged from R2; all default-performance gates remain pending.
- Frozen parent `c7218b734c300c207c6f69959338aad2eb4e9fb3`; source input `d8f3ac0c83e8278269c8548c3ccb9952272e6f4e`. No old research archive or CI definition imported.
- Prior evidence remains bound to its tested SHA: [typed checkpoint](https://github.com/nazozero/nazo-state/blob/5c099d22afc5e9f9fd372fc161b5402f5a94aa91/research/pr158-session-a/lua-typed-start-20261212/CHECKPOINT.md), [Task-scope fixed](https://github.com/nazozero/nazo-state/actions/runs/48960274516), [common counterexample](https://github.com/nazozero/nazo-state/actions/runs/48960267753/job/150587612973). Prior independent receipts alone do not validate this combination.
- Native three-way composition preserves current H diagnostics/engine/effects blobs and lib logic, both parser-boundary hooks and complete current turn_admission_tests.rs. The terminal latch and A/F owner/real-join mechanisms are inherited from d8.
- Lua keeps Task field-drop order: socket/Permit, unique claim, then one slot-only cancellation. The real reactor consumes cancellation and wakes waiting clients. This wake is unchanged from d8; the new waiting-peer control adds evidence, not a new production wake. Healthy work keeps Finished ownership and ends its entire Task scope before the next receive.
- Current Source-failure oracle is adapted and renamed for this cancellation protocol; its old Finished-with-active-Permit receipt is not reassigned. The new real-reactor control first observes the second Lua peer's registration self-wake consumed and its Worker wait still blocked, then permits Source failure. It requires both failed sockets, an unaffected ordinary peer, actual worker join and first Native reopen. Its Source-release sender drops before Reactor during assertion unwind.
- Original typed controls remain exact files or exact prefixes: no old 29-test body rebuilt. Current healthy-owner expectations stay (1,1,2) and natural shutdown. Both legacy infinite-script controls remain ordinary tests, not ignored, and passed in the current selected gate below.
- Next: unchanged existing full capability/correctness CI on this exact tree. No workflow change or skip-ci marker; neither prior receipts nor this selected 48-test result substitutes for the whole-tree gate. Actual default release throughput/P99/CPU/memory, first-use and unused-Lua resource costs remain pending.

## Local correctness evidence (2026-12-12)

- Tested source `de62a640734bd21b42f76c708b20e91a07a3060d`, tree `deaa5f30720546364a5b26fe133ba27c6adeacc7`; this documentation child keeps every product byte unchanged. Completed at `2026-12-12T10:44:07Z`: **48/48 passed, 0 failed/ignored** (original typed 29 + current 3 + parser 2 + terminal 6 + legacy 2 + F 6). Receipt confirms source and ELF unchanged.
- Actual all-features server lib test build: Rust 1.100.0, O0/debug0/CGU128/LTO-off; debug assertions and overflow checks enabled; Cargo artifact `fresh=false`. This is correctness evidence only. ELF SHA256 `9075b54f31d81e0bff9f65908e07ee677a4fcbd9b57a16c1b901487d4f0b634d` at `/tmp/nazo-state-a-correctness-20261212/target-lifecycle-o0/debug/build/nazo-state-server/752b67bbcda33e3a/out/nazo_state_server-752b67bbcda33e3a`.
- Evidence directory: `/tmp/nazo-state-a-correctness-20261212`. Existing receipts and logs are referenced in place; no archive copied or replay performed.

| Existing evidence file | SHA256 |
| --- | --- |
| `lifecycle-o0-build-current-lifecycle-de62-all-r3.json` | `469c96771e377812ca861f67c2f6370197b5ad5e0b2e290cf12702e57b4b3a86` |
| `current-lifecycle-de62-witnesses.json` | `14604cbec51e8c0f7032193752027143eeec6cd3bd673d5f16961dc819a13d15` |
| `selection-current-lifecycle.json` | `b2679e6317f22e257824b33ff039d8b76144f1d8152e3e1d396dbd572c5e65fd` |

- Original PHASE/affinity witnesses: 29 entries valid, all 8 required observations present and ordered, no rejected observation. The selection records exact test names; the build receipt records per-case logs and actual codegen.
- Attempts `current-lifecycle-de62-all-r1` and `-r2` stopped at Cargo sparse-worktree target/crate manifest setup (exit 101, zero tests). Product source stayed unchanged; these are not product failures or test passes.

## Focused join boundaries within the existing full suite

New/adapted:

- `script::work::tests::accepted_task_cancelled_once_when_source_panics_before_entering_its_view`
- `script::work::tests::healthy_task_releases_runtime_delivery_and_task_tails_before_the_next_receive`
- `script::work::ownership_tests::source_cancellation_wakes_an_already_waiting_lua_peer`

Existing bodies, unchanged:

- `turn_admission_tests::turn_pause_published_between_commands_finishes_before_next_frame_parse`
- `turn_admission_tests::turn_pause_starting_at_next_frame_parse_does_not_await_the_previous_command`
- all six `client::pause::terminal_tests::` controls
- `runtime::tests::binding_unwind_before_lua_activation_releases_native_on_first_attempt`
- `runtime::tests::single_view_unwind_releases_all_runtime_owners_before_native_reopen`
- `runtime::tests::first_lua_source_unwind_is_joined_before_native_reopen`

These 14 boundaries are a review map, not a replacement gate. They and both legacy controls passed in the selected 48-test run; wider lifecycle/interleaving coverage still requires the full-suite result.

## Full-suite correction after 35d733bd

- Preserve failed [run 48966736901](https://github.com/nazozero/nazo-state/actions/runs/48966736901): default job150608103181 had404 passes/6 F fixture failures; without-Lua job150608103187 had364/1. Unused Lua never entered a Source, while the old fixture always awaited its eager worker. Failed SAVE retires one Source view while the reusable shutdown owner stays alive. These are distinct fixture assumptions, not performance observations.
- The direct-reactor fixture now owns the real outer `runtime::Owner` join boundary. Its original receiver observations remain before terminal cleanup; unused and actually joined Lua are recorded separately. Failed SAVE still checks receiver/epoch/offset/GET/PONG, then final cleanup requires two retired views on one actually exited/joined shutdown worker.
- One added control performs primary EVAL, real FULLRESYNC and snapshot GET, proves both Lua and receiver Source owners live together, observes receiver revocation before cleanup, then requires actual outer joins and no retained Source. No test was ignored, removed or given a longer timeout.
- Fix current Clippy/capability closure locally: preserve inline Task/Completion ownership with narrow documented lint attributes, retain short-circuit/atomic ordering, move one test module unchanged, and match the mpsc import to cfg(cluster). No global lint or CI gate was weakened. Independent source/fixture review passed; new execution results are still pending.

## R2 actual local execution

- Source `87b649308d76160e49b6407e62dfd3aeb7966ab2`, tree `3b59b5ebd67185f046053128079fc48158219f0e`: fresh all-features O0/debug0/CGU128/LTO-off build, 69.029 seconds; ELF `5b694d49be71a29c81ac2cb628266b8d2e3ce777574985861da344e6296ef1f7`. All seven F controls passed, including real Lua plus connected receiver. Same ELF then ran the complete lib suite in one process: **411 passed / 0 failed / 1 existing manual ignored**, exit0, 20.164 seconds; source and ELF unchanged.
- The ignored `native_io::linux::ring::tests::readiness_rearm_cancel_and_slot_reuse` is the existing Linux research-uring manual kernel probe; its entire source blob is unchanged from c721/d8. It was not run or newly ignored. The wrapper's extra ignored=0 requirement produced `passed=false`; preserve that raw receipt and its separate qualification, not a fictional 412/412 result.
- Evidence stays in `/tmp/nazo-state-a-correctness-20261212/`: `lifecycle-o0-build-current-lifecycle-r2-all-r1.json`, `full-suite-current-lifecycle-r2-all-r1.json` (SHA256 `8c11a5ec8a0ed3e1137fdbd587bf0612b18bc9473b917a9ecafba38724baf06a`), and `full-suite-current-lifecycle-r2-all-r1-qualification.json`. Full capability/Clippy CI and all default-release performance remain pending; no performance adoption.

## R3 existing concurrent-terminal oracle correction

- Preserve R2 source `d155acf21ef7cb66139631d3240879213650b451` and [run 48969706755](https://github.com/nazozero/nazo-state/actions/runs/48969706755): 15 successful jobs, one failed without-JSON job150617482120 (410 passed/1 failed), two branch-excluded jobs skipped. Default, without-Lua, without-Search, without-Replication and Clippy passed. All seven new/adapted F controls passed in the failed job.
- The failed existing `all_generations_and_concurrent_terminal_callers_wait_for_tls` had a one-shot working-lock sample after observing the first joiner. A second joiner can still be in its short cancellation prefix at that instant. The old log omitted the individual booleans, so the original failure's exact false field remains unknown.
- Test-only correction: within the same original GUARD, observe joining and simultaneously acquire apply then state; reset both sampled booleans each iteration, release both guards, then retain every original blocked-TLS/two-joiner/three-generation/rejection/actual-join/registry/idempotence assertion. Print all observations before cleanup can mask them. No production byte or timeout changed. Independent static review passed; focused without-JSON execution and the unchanged full CI are next.
- Corrected test blob `320a0b10fd4ed5d20fc50c9fadcabb30bc2d105d`, SHA256 `f57e3f9efdacc0211e2ff65eebbbfd97201f56028b9170470d717ce37143aa8f`. No performance result or adoption is inferred.

- R3 focused source `d345acd2c5bb0bca594048f3ab08000605a2f028`, tree `fc8761da9bc56583ff29585c77873dd8df670c1e`: fresh 60.233-second build with the exact without-JSON capability set (`lua,search,replication,cluster,sentinel,vector,timeseries,probabilistic`), then the exact corrected test passed (1/1, no ignored/timeout). Source and ELF unchanged. Local O0/debug0/CGU128/LTO-off differs from CI debug2 and does not replace that gate. ELF `75b54b1636fdb80e5c5b992bf79cb8a67738171ac0d60640eb3c83db645338e4`; receipt `lifecycle-o0-build-current-lifecycle-r3-without-json-r1.json`, SHA256 `c7204f9c0769629447a214ba94d76851c48e45f94863c54268c21efbea3e1283`, remains in the evidence directory above. This documentation child changes no test/product bytes.

## R4 Source-entry failure fixture ordering

- Preserve R3 [run48971907108](https://github.com/nazozero/nazo-state/actions/runs/48971907108): job150624409514 without-Search395/1 and job150624409590 without-Replication209/1 failed the same `failure_during_source_entry_still_leaves_a_joinable_worker`. The original receiver-terminal oracle correction passed its affected without-JSON job. The new failure records expected Source-entry panic followed by `gone` thread IDs721/162 versus worker722/163.
- `install(db)` now uses borrowed typed configure/ensure. If the worker exits before that call returns, the installer's temporary Arc can be the final owner; requiring its final destructor on the worker without controlling this lifetime is a fixture race. Retain the Source-entry channel until install returns and readiness is observed, require exactly one remaining strong Source owner, then disconnect the channel. The real worker still panics before its receive loop; both failed/idempotent joins, exact worker destructor, weak expiry, configured state and Waiters strong-count assertions remain. The original15-second GUARD is unchanged; no production byte changed.
- Independent static review passed. Existing start controls still cover pre-spawn rejection, post-spawn initialization error/panic with a retained native handle, creator unwind before sender publication, and terminal stop/concurrent join during readiness. Next: the changed fixture and three adjoining initialization/publication controls in the actual without-Search feature set, then finish full CI qualification before default-performance execution.

- R4 focused source `04222cf676fdfa413fe850a90dcadd67ed77324c`, tree `8c2687a5df2729478f9a7e7d1b6730cb66e67298`: actual fresh without-Search build (`lua,json,replication,cluster,sentinel,vector,timeseries,probabilistic`), O0/debug0/CGU128/LTO-off, 61.055 seconds. Changed Source-entry failure plus post-spawn error/panic, creator pre-publication unwind and terminal-during-readiness controls passed **4/4**, no ignored/timeout. Source and ELF unchanged. ELF `2c6821a246de8cfa582d5d49ff647e1bf29660e11172a767a90d793fa0c8d1dd`; receipt `lifecycle-o0-build-current-lifecycle-r4-without-search-r1.json`, SHA256 `90dc2110f9d1c79f8b6ecdddb9be9c9ee11dc5d34b0104d54bb7feff1b895e40`. No default-performance inference. This documentation child changes no test/product bytes.
