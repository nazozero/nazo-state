# Session C continuation — PR #158

Updated 2026-12-12 18:57:10 Asia/Shanghai (10:57:10 UTC).

## Identities

- main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; latest verified PR `493ae079bae68d83fcee81c67a25ab261b977554` (docs after Lua fixes `9208a473`/`c7218b73`). No C product/Cargo overlap from 3cc; retain Lua fixes on eventual integration.
- D1 source `593384296395e922392b1c5e895fc769dee1e842`, parent `3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a`.
- Frozen D1 study `5dd982370e2db6e355174a01cb333d81c6d55aa6`; never restarted or modified.
- D2 source `9954b5e87efd7d4c49c9ae9db3739bdd2839c909`, tree `5a3da5775aaeada65f4269d592df13e668067276`, sole parent D1. Branch `research/pr158-session-c-deferred-name-20261212`; only engine, private dispatch macro and manifest differ from D1.
- Frozen D2 study `c2ac0c04057af7a958122456b24ffac3927e5865`, tree `890d560004dfe877891ad642c10b83e0af1145d6`, sole parent D2; branch `research/pr158-session-c-deferred-name-study-20261212`. Actual native tree/parent/clean checkout verified. Never push updates to this active study branch.
- Continuation branch `research/pr158-session-c-resume-20261212`. A owns integration; no PR/main push or new PR.

## Decisions and evidence

- Inherit TCP26 rejection and P5 S1/S3 non-adoption. Do not rerun/requalify old S3 Write. Prior compact record: `b0e46101cc601b26b19b063a6325f76dcf613afd`, earlier detail `c316d25ec444245134072c7700c49f7613736c00`.
- D1 ordinary CI [48956405417](https://github.com/nazozero/nazo-state/actions/runs/48956405417): 16 success, 2 skipped. Source gate only.
- D1 default study [48958203163](https://github.com/nazozero/nazo-state/actions/runs/48958203163), job `150581049026`, attempt 1: **336/336 complete, 21/21 eligible**, `completed_valid_pairs`, success at 10:31:17 UTC. Actual default O3/ThinLTO/CGU1/debug1 and exact Embedded rlibs verified; two oracles 8/8 each. Write main-task and Memory/Sync worker/physical-endpoint gates pass. Four independent group preflights/reopens pass; not a per-timed-window grouping claim. Original adverse stop did not trigger.
- **D1 HOLD, not adopted.** Ordinary TCP has useful increments (R2 TCP4 GET T +11.765%, total CPU/op -4.700%, batch P99 -6.481%, all four pairs), but four Embedded cases have PSS +10.324/+14.833/+10.713/+15.830%, all 16 pairs adverse. Existing absolute receipts show +696 to +1344 KiB PSS. R3 TCP4 GET P99 +0.388% and Sync T -0.965% also remain. Do not subtract AA drift or infer runtime memory from ELF/build RSS.
- New artifact `16611979038`, 6113680 B, SHA256 `0783438f2f56ebea1950c591f1d57029425c76775b40b8f3788f993e5fa7e127`. Summary SHA256 `cb959c09f30439d004854ea484b69b94dcbf3de4197875feb75b6d24c80fb3c2`; identity `bb3b9928d8fc992ae3552cc422ca77b1e6f4000a51aeeac0ba516f5ffa999ef4`. One GitHub download API; four JSON extracted. A targeted 627686 B cached-range read first inspected `runs.jsonl` (SHA256 `6133a720f1e5e03a5ec2af7e781e662edb061f291adf95dcf3d742e178c6b9f3`) for the 32 Embedded AB absolute-memory receipts. No repeated GitHub download, old-data recalculation or rearchive.
- Local new evidence: `/workspace/scratch/e34dc25a3a1b/d1-results-48958203163/`; canonical result/limitations: [7650061980](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7650061980). Both independent reviews agree on HOLD.
- D2 defers normalized name bytes to extension fallback; 34 arms/70 literal IDs and 15 OR comparisons reuse existing identity, with unchanged 32B gate, Args, ABI and finish order. Two static reviews and Rust1.100 formatting passed; ordinary [48963281785](https://github.com/nazozero/nazo-state/actions/runs/48963281785) finished 16 success / 2 skipped. No D2 performance result. [Source coordination](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7649965506).
- A owns registered Stats-owner, retained-turn and tracking candidates; do not repeat them. A's three Native follow-ups at [7649792082](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7649792082) also remain inherited. H's 16-client hclean/main deficit is not a TCP4 or current-head measurement.

## Unfinished / next action

1. D2 default experiment [48965844358](https://github.com/nazozero/nazo-state/actions/runs/48965844358), job `150605325776`, attempt 1, started after source gates and two controller reviews. At 10:57 UTC the fixed-materialization/build/panel step was in progress. One run only; no restart/re-push. Separate ordinary study CI `48965844294` is not performance acceptance. [Launch and A/H coordination](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7650324556).
2. Await this run and read its new evidence once. Exact source chain is `3cc -> 593 -> 9954 -> c2ac`; comparison remains 3cc against combined D1+D2. Original 21-case/336-max/304+conditional32, gates/oracles/timing remain; 57 functions and four helpers unchanged. Wrapper SHA256 `f075836851fd3a6c6e64f7a5d0321ea9471042c4bca32bf2255899e83fdf05b3`; generated controller `de1cb1e2ce182e0bf0e89480a91d7c2a90452a4056470299f3226aac69300ba2`, plan `f7a30fc8a501a3cd2d94563891e923356abdc95375a0dadfee337dd84a3635c7`. Reuse diff/identity receipts retained by workflow.
3. Same-read smaps classification is observation only, not a new gate; missing fields remain unavailable. Keep Embedded absolute memory, hash fallback, R3 GET and Sync counterexamples in acceptance. Do not add D1/D2 percentages or reuse AA as a drift correction.
4. A must preserve later Lua fixes, refresh manifest and test the actual integrated tree versus main. Global regression acceptance remains unfinished. No PR merge/main push/new PR; H retains 655 ownership and local heavy lock is preserved.
