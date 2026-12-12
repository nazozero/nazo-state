# Session C continuation — PR #158

Updated 2026-12-12 18:40:28 Asia/Shanghai (10:40:28 UTC).

## Identities

- main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; latest verified PR `c7218b734c300c207c6f69959338aad2eb4e9fb3` (Lua Task-exit correctness fix).
- D1 source `593384296395e922392b1c5e895fc769dee1e842`, parent `3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a`.
- Frozen D1 study `5dd982370e2db6e355174a01cb333d81c6d55aa6`; never restarted or modified.
- D2 source `9954b5e87efd7d4c49c9ae9db3739bdd2839c909`, tree `5a3da5775aaeada65f4269d592df13e668067276`, sole parent D1. Branch `research/pr158-session-c-deferred-name-20261212`; only engine, private dispatch macro and manifest differ from D1.
- Continuation branch `research/pr158-session-c-resume-20261212`. A owns integration; no PR/main push or new PR.

## Decisions and evidence

- Inherit TCP26 rejection and P5 S1/S3 non-adoption. Do not rerun/requalify old S3 Write. Prior compact record: `b0e46101cc601b26b19b063a6325f76dcf613afd`, earlier detail `c316d25ec444245134072c7700c49f7613736c00`.
- D1 ordinary CI [48956405417](https://github.com/nazozero/nazo-state/actions/runs/48956405417): 16 success, 2 skipped. Source gate only.
- D1 default study [48958203163](https://github.com/nazozero/nazo-state/actions/runs/48958203163), job `150581049026`, attempt 1: **336/336 complete, 21/21 eligible**, `completed_valid_pairs`, success at 10:31:17 UTC. Actual default O3/ThinLTO/CGU1/debug1 and exact Embedded rlibs verified; two oracles 8/8 each. Write main-task and Memory/Sync worker/physical-endpoint gates pass. Four independent group preflights/reopens pass; not a per-timed-window grouping claim. Original adverse stop did not trigger.
- **D1 HOLD, not adopted.** Ordinary TCP has useful increments (R2 TCP4 GET T +11.765%, total CPU/op -4.700%, batch P99 -6.481%, all four pairs), but four Embedded cases have PSS +10.324/+14.833/+10.713/+15.830%, all 16 pairs adverse. Existing absolute receipts show +696 to +1344 KiB PSS. R3 TCP4 GET P99 +0.388% and Sync T -0.965% also remain. Do not subtract AA drift or infer runtime memory from ELF/build RSS.
- New artifact `16611979038`, 6113680 B, SHA256 `0783438f2f56ebea1950c591f1d57029425c76775b40b8f3788f993e5fa7e127`. Summary SHA256 `cb959c09f30439d004854ea484b69b94dcbf3de4197875feb75b6d24c80fb3c2`; identity `bb3b9928d8fc992ae3552cc422ca77b1e6f4000a51aeeac0ba516f5ffa999ef4`. One GitHub download API; four JSON extracted. A targeted 627686 B cached-range read first inspected `runs.jsonl` (SHA256 `6133a720f1e5e03a5ec2af7e781e662edb061f291adf95dcf3d742e178c6b9f3`) for the 32 Embedded AB absolute-memory receipts. No repeated GitHub download, old-data recalculation or rearchive.
- Local new evidence: `/workspace/scratch/e34dc25a3a1b/d1-results-48958203163/`; canonical result/limitations: [7650061980](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7650061980). Both independent reviews agree on HOLD.
- D2 defers normalized name bytes to extension fallback; 34 arms/70 literal IDs and 15 OR comparisons reuse existing identity, with unchanged 32B gate, Args, ABI and finish order. Two static reviews and Rust1.100 formatting passed; ordinary [48963281785](https://github.com/nazozero/nazo-state/actions/runs/48963281785) is pending. No D2 performance result. [Source coordination](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7649965506).
- A owns registered Stats-owner, retained-turn and tracking candidates; do not repeat them. A's three Native follow-ups at [7649792082](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7649792082) also remain inherited. H's 16-client hclean/main deficit is not a TCP4 or current-head measurement.

## Unfinished / next action

1. Finish D2 source CI. Prepare/review a small native-Git wrapper reusing frozen D1 helpers; exact source chain must be `3cc -> 593 -> 9954`, with baseline 3cc for the combined increment. Do not compare only against D1 and add percentages.
2. Preserve the full 21-case/304+conditional32 panel and all gates if launching D2. The sole new observation is retaining classification fields from the same already-read smaps_rollup; no extra process read, changed timing, gate, oracle or driver. Freeze identities/diff before launch. No D2 performance run has started.
3. Keep Embedded memory, hash fallback, R3 GET and Sync counterexamples in acceptance. Even a qualified C result needs A's actual integrated tree versus main; global regression acceptance remains unfinished. No PR merge/main push/new PR; H retains 655 ownership and local heavy lock is preserved.
