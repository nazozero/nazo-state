# Session A: held Native put entry candidate

Updated 2026-12-12 18:38:03 +08:00. Owner: session A / counter_audit. Status: **HOLD; no build, runtime test, new ELF, or performance run**. No PR integration or push was performed by this subtask.

## Frozen sources and three separate held production layers

- Base: `c7218b734c300c207c6f69959338aad2eb4e9fb3`; tree `080fec200f737e4b37a514b3742de488670668e4`.
- Common oracle P: `a038a2a0ddbbebbbd4f9fc8565eb86f6227cd9e2`; tree `ef5ff7c1ec864ba78bc338cf73f31d805bc33613`; branch `research/pr158-a-native-put-entry-common-20261212`. P changes only the two service test files and the current source manifest over c721. It has no held production patch.
- Layer 1, singleton: `0527fb5149ff44855882f5934254dcb77973f678`; tree `8f33c935f4491916eef000460ce5b0087e133ed4`. Replays actual-parent product/test patch from `3213d1caf9c53f4765212f7211ca6ac4badfb5c7`. **HOLD**.
- Layer 2, service Bridge: `9b7aae3a3cb56b4fedb8c59361b55501f659c452`; tree `ef2d7f020ce275aeda456db5088b1d22dc9f5ba1`. Replays actual-parent product/test patch from `5ae8467b2eafd07c776244ac1ee3727566fc2614`. **HOLD; original ordinary-path regressions remain**.
- Layer 3, new put entry: `40118c65c8547c7d91b6062a3c82a1a1bf110f43`; tree `edcb76f97a9dc4fee30ca12b968a8e94074c97db`. Adds 19 lines only in `crates/nazo-state-server/src/memory.rs` plus current manifest. **HOLD; uncompiled/unmeasured**.
- N branch: `research/pr158-a-native-put-entry-20261212`. This checkpoint commit adds documentation/manifest only over the N production source above. No C NativeCall/dispatch, F/typed, Lua, or Counter candidate is added.

## Mechanism and semantic boundary

Full service Search builds now keep `Some(at)`'s unchanged `indexing::borrowed_update` in a separate `#[inline(never)] put_with_deadline` helper. `None` keeps the inherited `native_put`. Non-Search builds retain the exact original borrowed-update fallback. The same `Instant` reaches `Change::Put`; error propagation remains before the unchanged successful `has_subexpiry` / `native_note_subexpiry` tail. No cold-frequency assertion is introduced.

Static checks passed: actual-parent patches apply cleanly; `git diff --check`; rustfmt 1.100.0 `--check --edition 2024` for memory.rs; helper expression equivalence to the prior deadline body after the receiver/Some binding substitution; byte-identical non-Search fallback and success tail. Session A/root independently reviewed the new 19 lines and original tail and found no static blocker. These are not compiler or runtime evidence. Source memory.rs SHA256: `6c2445f2e5c9229fae76e0efc324f55f957809024c5baf53472fbc5b778537cd`.

## Retained evidence and adverse results

Existing evidence only: `/workspace/scratch/9b095fa4a08b/native-service-bridge-hotpath-review/REPORT.md`, `normal-identity-reference.json`, `observed-metrics.json`, and `asm/native/memory_put.txt` in that report directory. Raw study remains `/workspace/scratch/9b095fa4a08b/native-service-bridge-ordinary-independent/{tcp,commands,request}`; no raw data were downloaded or recomputed here.

The report's actual Commands ELF is old source 5ae8467b, SHA256 `fc609d795ccfbc6c9a808ddda25bf67cc179debf47098821133ebfb3a33e5db8`; it is neither this new candidate nor a TCP ELF. Its put saves six registers and reserves `0x1e8` before checking the deadline; the None branch calls `replace_one` at +0x16e. Assembly text SHA256: `89d5f21ff913646b1993e7e1b9928e460996ec27a8bde401401f9fcab65b7469`. This supports a new, falsifiable entry-frame mechanism only; it does not establish a gain or explain GET.

Preserve the old separate 3-block p0/c0/p1 results (throughput median vs p0 / p1): tcp/get **-0.860% / -6.944%**, tcp4/set **-2.527% / -4.500%**, commands/set **-6.539% / -4.838%**, commands/mixed20 **-1.750% / -10.212%**, request/set **-2.227% / -2.210%**, request/queue8192 **-4.191% / -2.930%**. The first two were worse than both parent controls in all three blocks. No independent Native-write gain is inherited as a combined net gain.

## Same common service oracle, exact names

The existing test-only diff is copied from `1e41e9ddb74845368adb4f6f3f2448ba2b998e4f` into c721, not its production ancestors. Diff SHA256 for the two files: `8e362899d91f60f85755154775801a29626037a93a17a61b3b6200ce1a90a442`. Both test files are byte-identical in P and N:

- `crates/nazo-state-server/src/memory/tests.rs`: `cb4fd2aff2157c70758c9e2dddc26ddea2e36f45aff4828542fc6006c517339c`.
- `crates/nazo-state-server/src/replication/primary.rs`: `8e2de7675a8432254dd889ac00e10e0d188a7dd318ad214110868c9cbac68010`.

Required in package `nazo-state-server` on both P and N:

- `memory::tests::service_put_preserves_deadlines_metadata_and_watch_publications`
- `memory::tests::service_put_publication_unwind_preserves_the_previous_row`
- `memory::tests::service_put_preserves_expiry_controls_for_expired_predecessors`
- `memory::tests::service_put_rearms_and_retires_real_subexpiry_alarms`
- `memory::tests::service_put_updates_an_active_search_projection` (service Search enabled)
- `memory::tests::service_put_requires_the_service_search_capability_for_stored_documents` (service Search disabled)
- `memory::tests::recycling_classes_and_deadlines_preserves_every_byte`
- `replication::primary::effect_tests::native_singleton_writes_are_captured_after_replication_is_enabled_late` (replication enabled; module is `effect_tests`)

The `memory::tests::service_put_` filter selects five tests with service Search and five without it. Keep the Search-disabled service boundary despite core feature unification. Also retain existing package `nazo-state` durable control `native::search::order::tests::permanent_puts_and_bulk_replacements_commit_document_metadata` on P and N, and run N's inherited `byte_memory::singleton_routing_tests::` plus `native::search::order::tests::singleton_` dependency controls. These tests have been identified, not run by this subtask; no new harness was created.

## Next gates; no experiment started

1. Run the same common oracle on P and N, with full defaults and the service Search-disabled boundary, plus the inherited dependency/durability controls. Preserve deadline, active/inactive Search, publication-unwind, subexpiry ordering, late replication/WAL capture and reopen behavior.
2. Obtain exact-SHA stock full-default release machine code, using the repository release profile (opt-level 3, debug 1, CGU1, ThinLTO); capture source, feature, compiler, ELF identities. Inspect the real service/Embedded call sites as appropriate. **None must no longer enter the old general `0x1e8` frame/spill path, and the same cost must not simply move into its caller.** The Some helper must stay separate. If this structural objective fails, remain HOLD before performance adoption.
3. Prepare only the current common P to Native-entry combination N independent comparison. Reuse matched ordinary GET/SET/MIX controls over TCP including multiple connections and Embedded; preserve P99, CPU and memory accounting and prior counterexamples. Do not mix F/typed or Counter into this study, pool panels, or treat native-only wins/CI success as acceptance.
4. Freeze any controller and final source identities before starting. This subtask stops at committed clean sources and this checkpoint; root owns subsequent execution and acceptance.
