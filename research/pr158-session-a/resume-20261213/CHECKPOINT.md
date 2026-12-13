# A continuation — 2026-12-13

## Frozen starting point

- main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; PR `1f146de293fc478e190aad1dd33cf4fe2500e68b`, open/draft/unmerged.
- A predecessor `44720d5120cb007f4d537af7460004f962b19161`, common ancestor with PR `c7218b734c300c207c6f69959338aad2eb4e9fb3`. Both product trees: src `f4f42e1a42d8d052eb40884598190b18d5a433d8`, crates `175db253b45667fda5f6f02ff95e3e0d3aee2f8b`.
- A/H3 `f8528fa4f3557bde7b89352c5254baedbc622367` and H evidence `160a78cd3ae315b29d0d04588828d63d54a99965` share `efc426a2f78de50981b067a648032b088471257d` with PR. f852 src `549945da735ca96951c72d59154c5358e55a61ba`, crates `e1d1a799239ae0fb8878cf0164d6b7643ddfb251`.
- PR Engine `49011104035` and Redis `49011105618` successful; duplicate Engine `49011105660` cancelled. No queued/in-progress Actions at startup. These qualify only 1f146de2.
- Coordination comments `7662917815`, `7663006236`. H owns sq6 and its branch; A uses this independent local checkout. No sq6 access, H edits, new PR or main push.

## Inherited decisions

Read predecessor `research/pr158-session-a/continuation-20261212/CHECKPOINT.md` at 44720d51 for immutable negative ledger. R4 is HOLD (ordinary TCP no clear gain, all 12 service memory alerts); C D1/D2, H3/H4/H5 are not wholesale adoption. First global run stopped at 506 AA / 0 AB due successful-window WAL retention, not product failure. No replay of those windows. H J6/J8/tally and H5 statistics-reader costs remain rejected/HOLD.

H #7659556349 permits incremental original-dispatch combination: diagnostics deltas e86b85c3 → bff10726 → a27a8ce1; access e139d8c6; embedded 734efbe8; only client.rs/clock_tests.rs from 82ad8287. H3 core is the cumulative `493ae07..5049a249 -- src`, not just its final commit. Neither has new combined performance qualification.

## Verified tracking increment · 2026-12-13 01:11:04 UTC

- `tracking-receipt.json` records product trees, exact commands, log hashes, failures and qualification limits. Original 14 tracking tests passed; common parent oracle 2 passed / 4 lifecycle failures. Candidate full default service library 257/257; minimal key-watch 6/6; all-feature core watch 7/7.
- Cold observer registration is now held by direct ON and the MULTI queue. Last observer retires only with no clients, retained keys or preparations. Prefix serial remains. Core weak cleanup releases an empty descriptor without dropping live WATCH or Search epochs.
- First candidate had 19/20 because the old atomic test discarded the new preparation before its scope. Test now owns it as the actual Transaction does; all atomic publication assertions remain. Added a four-thread registration/last-owner control.
- Redis 8.12.0 actual reference confirmed OFF/re-ON retains old reads. New RESP2/3 retirement cases produced 152 reference observations; integrated TCP comparison remains pending.
- Exact parent default release at 1f146de2 failed with rustc SIGKILL (exit 101), no server ELF. Jobs=1, O3/ThinLTO/CGU1/debug1 unchanged, concurrent separate dev build disclosed. No fallback profile or performance claim. Prepare independent default producer for main, parent and the minimal integration.

## Next

1. Tracking increment is remotely committed as `a2fd93cd8cb0e84a09381c19412167f0fda20ded` (tree `a9e1d24a1ba8b48bf32e25749ec6a12347dd3851`). Complete actual protocol comparison on the integrated server.
2. Reconstruct only accepted H file deltas on the PR product, review cumulative H3 separately. Refresh the manifest from exact changed Git files without dropping sparse unrelated evidence.
3. Build/freeze the actual default integration and main; perform new same-host, balanced randomized comparisons and same-ELF controls. Ordinary GET/SET/MGET/pipeline/mixed, Native and Commands remain distinct; no inherited independent gains substitute for this integration.
4. Push verified increments and final integration to existing #158 only. Preserve all adverse results. Global acceptance remains unfinished.

## Minimal integration freeze

`integration-freeze.json` records the actual src/crates trees and selected per-file H increments. The independent core H3 part is `493ae07..5049a249 -- src`; R4/C service routing and H4/H5/J6/J8/tally remain excluded. Core all-features: 268 passed, 2 existing ignored, 0 failed. Service library and embedded command suite are running. This is a research freeze, not adoption.

The default producer `.github/workflows/pr158-a-resume-default-release.yml` builds frozen main, parent and this commit on independent runners with the untouched release profile. It discloses build-only swap, saves actual compiler commands, feature/profile receipts, ELF identities and separately linked public Native/Commands drivers. Build and measurement are separate. No source or timed output from sq6 is used.

Local Git has no write credential. The authenticated connector transferred UTF-8 Git blobs and verified the complete Git tree exactly, then created the A branch; no Base64 or force push. Future ref updates must use an expected-parent lease and preserve the exact local/remote tree.

## Refinement after 450bfe8f

- 450bfe8f default service library 260/260 and EmbeddedCommands 12/12 passed. Core 268 passed; two ignored entries are subprocess crash-test entrypoints, whose parent tests ran.
- Actual Redis tracking suite (now includes queued Lua and Lua-error) ran 2,940 comparisons, with six unknown-command-in-MULTI error-text differences. `refinement-receipt.json` preserves every difference and the raw digest. Queue admission now uses the already resolved metadata to return the direct unknown-command response; EXECABORT/absence semantics remain. Reduced-feature controls explicitly compare full direct/MULTI error bytes. This observable error repair is intentional, not normalization.
- H supplied LRU correction 3384bffb and evidence 4146cfb. Only access.rs is applied after e139d8c6. Existing LRU/LFU counterexamples and complete-cycle ABA limitation remain; no H performance evidence is reassigned to this combination.
- First producer 49050412607 is unsuccessful: main compiled with the real default profile, then collector failed on -vv build-script stdout. Retain artifact16648429004 and all other job evidence. The corrected producer saves ELF before parsing and rlibs before driver linking; its parser/profile assertions were checked against the real failed main receipt (39 artifact records, 126 non-JSON lines). A successor default build is necessary because the failed collector did not retain its ELF.
- New tracking tests and default debug binary build are running. Further feature, wire and actual default release acceptance remain open. No update to PR head or main.
