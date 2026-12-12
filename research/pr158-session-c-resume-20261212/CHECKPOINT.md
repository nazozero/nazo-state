# Session C continuation — PR #158

Observed 2026-12-12 18:06:16 Asia/Shanghai (10:06:16 UTC).

## Identities

- main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; PR `9208a473f10795ac6298f92698366687f83a1f9e`.
- D1 source `593384296395e922392b1c5e895fc769dee1e842`, parent `3cc013eaa71d4b2ddee829ff5b260ccd50d9ac9a`.
- Frozen study `5dd982370e2db6e355174a01cb333d81c6d55aa6`; source and controller unchanged in this continuation.
- Continuation branch `research/pr158-session-c-resume-20261212`. A owns integration; no PR/main push or new PR.

## Decisions and evidence

- Inherit TCP26 rejection and P5 S1/S3 non-adoption. Do not rerun/requalify old S3 Write. Prior compact record: `b0e46101cc601b26b19b063a6325f76dcf613afd`, earlier detail `c316d25ec444245134072c7700c49f7613736c00`.
- D1 ordinary CI [48956405417](https://github.com/nazozero/nazo-state/actions/runs/48956405417): 16 success, 2 skipped. Source gate only.
- D1 default study [48958203163](https://github.com/nazozero/nazo-state/actions/runs/48958203163), job `150581049026`, attempt 1: **already running**, started 09:32:11 UTC. At takeover the combined build/verify/measure step remained in progress; no internal-stage or performance claim.
- This supersedes the frozen study checkpoint's stale "not submitted/not started" text. Do not push the original study branch: its path-filtered workflow has `cancel-in-progress: true`.
- Read-only source/controller reviews found no blocking issue. Preserve actual default builds, exact Embedded rlibs, 304 Memory/Embedded then conditional 32 persistence windows, original stopping rule, Write main-task qualification, Memory/Sync active named-worker and physical-endpoint qualification. No measurement was restarted.
- The panel compares D1 against its parent, not current main. Even a qualified result alone cannot establish removal of the main-to-PR regression.
- PR 9208 correctness runs `48958669619`, `48958665780` and Redis behavior `48958669712` succeeded. These are not performance results.
- Takeover / A-H coordination: [7649655009](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7649655009).

## Unfinished / next action

1. Follow existing run 48958203163 to completion without duplicate launch. Read bounded new summary/identity/oracle evidence once; retain failure, partial and negative outcomes. Do not recompute or download old artifacts.
2. Evaluate D1 qualification and paired outcomes, especially ordinary multi-client TCP and Embedded GET. No automatic adoption from CI success or from the expansion stopping rule.
3. Share decision and exact evidence with A/H. Coordinate shared Args/runtime/owner changes before implementation; H owns its 655 experiment. Maintain the existing shared heavy-lock inode; no local build or performance load was started at takeover.
