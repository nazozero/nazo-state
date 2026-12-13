# A continuation 2 checkpoint

## Current accepted increment, integration next

- Remote PR remains `e7113e8e`; main `6b95449d`. Only A and H continue; A does not use H's pu5/iqu hosts or modify H branches. No main merge, new PR or release.
- Tracking Scope v2 source `9366581f` (src `a4387d53`, crates `3167eee1`), controller `c80ded80`. Default producer `49089967796`, measurement `49091401174`; source/controller CI `49089967773`/`49091401128` each 16 successes/2 conditional skips. All four ELF hashes/Build IDs and actual O3/ThinLTO/CGU1/debug1 verified. Native is exactly e711, not remeasured.
- 228 TCP + 144 command-interface windows complete, steal zero; both reporters reproduced byte-for-byte. `TRACKING_DROP_DECISION.md` and `tracking-drop-evidence/` retain all raw reports, AA, PSS and adverse results. V2 qualifies as an independent local increment; PR integration is the next action, not yet done in this checkpoint.
- Ordinary TCP GET/SET/MGET/mix QPS +1.96/+1.45/+1.90/+1.62%, CPU -1.52/-1.18/-2.46/-1.64%. Commands MGET -0.83% QPS/+1.19% CPU/+1.02% P99, TCP P1 P99 +1.44%, TCP PSS paired +73 to +460.5 KiB retained. Default ELF proves inactive Hub entry/drop calls removed; active helpers unchanged, TCP step +125 B versus v1. No new state/allocation/clock/synchronization or deferred work.
- Global acceptance FAILS: v2/main ordinary TCP QPS -36.80/-41.13/-38.12/-38.06% on this host. Native variable-write failure is unchanged. Do not claim overall recovery or add independent gains.

## H independent handoff

- H `85f0e73c` has e711 as its sole parent and changes only embedded.rs, diagnostics.rs, diagnostics/cpu.rs plus manifest. It replaces the e40/f075-dependent candidate. H25 raw two-host handoff and CI `49091616118` are pending A's complete review. No f075 combination is adopted.
- `H25_REVIEW.md` records the source/Redis 8.12 diagnostic contract review. Sample occurs after admission and before Probe start; reused cumulative CPU checkpoints remain conservative upper estimates. The 8 us age is not an error bound; J22's 1,003 us sample difference and threshold changes remain. Accurate counts, RESET and command wall timing stay required. Do not mistake approximate CPU fields for exact counters.
- H owns observation/access/usage work. J8/J12/J14 continuous-reader, exact-count and memory costs remain rejected evidence; no repeats. H J24 clock fallback/second-boundary work is not yet qualified.

## Retained adverse history — do not rerun unchanged products

- Tracking v1 `598e95e3` / `1a6dadc9`: 372 correct, both CI 16/2, qualified only as evidence; HOLD superseded by v2. Exact files at evidence checkpoint `ce26e317`, `TRACKING_DECISION.md`/`tracking-evidence/`. Commands 4-caller GET -3.62% QPS/+4.30% CPU remains.
- H19 standalone `23008ea4` / `28317b28`: 534 correct, both CI 16/2, HOLD. `ded943d4`, `VIEW_DECISION.md`/`view-evidence/` retain Native MGET improvement and ordinary TCP GET/4KiB regression, plus Native variable-write failure. Original table files remain restored.
- Admission aggregate `15d4c566` / `ca35a1e1`: 372 correct plus four lifecycle processes, CI 16/2, HOLD. `fa5b1fea`, `ADMISSION_DECISION.md`/`admission-evidence/`. GET CPU +3.80%, post-control GET -2.93% QPS, 4KiB P99 +7.23% with AA +5.93%. Original e711 admission retained.
- Lua queue b868 HOLD; thread-only 7abb/combined f781 HOLD. First-use EVAL wall +9.60/+9.17%, CPU +45.87/+38.73%; startup-through-first +2.37/+2.18%. No savings from shifted first-use work. Previous 180-window failed AA and +94.50% same-ELF P99 remain valid, not retrospectively passed.
- Native route 871, R4 53d5476e, C9954, P5/S3/TCP26 and inner Probe experiments remain held/rejected. Parser-boundary admission retention blocks PAUSE ACK; Release-only Activity exit admits a lost wake. Do not repeat these variants. Detailed older lineage and profile receipts remain in `../resume-20261213/CHECKPOINT.md` and Git history.

## Next

1. Persist this complete stage, integrate only the two v2 tracking production files and regenerated manifest into current #158 using a head lease; record resulting SHA and actual CI.
2. Complete H25 independent raw/product/CI review when H publishes it; do not rerun J22/J23 or use their combination gains.
3. Measure any final combined default product as a combination. Continue ordinary TCP/main and Native variable-write work; the global task is not complete.
