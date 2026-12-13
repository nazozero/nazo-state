# A continuation 2 checkpoint

## Current integrated increment and checks

- Remote PR is `cfade0b16de1c2d3664c87a0bf37dd75e28e5fb7`; main remains `6b95449d`. Only A and H continue; A does not use H's pu5/iqu hosts or modify H branches. No main merge, new PR or release.
- Tracking Scope v2 source `9366581f` (src `a4387d53`, crates `3167eee1`), controller `c80ded80`. Default producer `49089967796`, measurement `49091401174`; source/controller CI `49089967773`/`49091401128` each 16 successes/2 conditional skips. All four ELF hashes/Build IDs and actual O3/ThinLTO/CGU1/debug1 verified. Native is exactly e711, not remeasured.
- 228 TCP + 144 command-interface windows complete, steal zero; both reporters reproduced byte-for-byte. `TRACKING_DROP_DECISION.md` and `tracking-drop-evidence/` retain all raw reports, AA, PSS and adverse results. V2 was integrated into #158 as `cfade0b1`; PR CI `49094137701` passed 16 jobs with two conditional skips. The Git-tree delta and two changed source hashes exactly match the measured candidate. Local disk-only manifest checking omitted 1,757 sparse paths; the independently validated e711 manifest plus exact Git delta proves their unchanged identity.
- Ordinary TCP GET/SET/MGET/mix QPS +1.96/+1.45/+1.90/+1.62%, CPU -1.52/-1.18/-2.46/-1.64%. Commands MGET -0.83% QPS/+1.19% CPU/+1.02% P99, TCP P1 P99 +1.44%, TCP PSS paired +73 to +460.5 KiB retained. Default ELF proves inactive Hub entry/drop calls removed; active helpers unchanged, TCP step +125 B versus v1. No new state/allocation/clock/synchronization or deferred work.
- Global acceptance FAILS: v2/main ordinary TCP QPS -36.80/-41.13/-38.12/-38.06% on this host. Native variable-write failure is unchanged. Do not claim overall recovery or add independent gains.

- A evidence commit `1a01610c` CI `49093247199` FAILED at source-manifest checking: 12 changed/new evidence paths were not registered. No production source mismatch. The failed job was read directly and retained in `tracking-drop-evidence/evidence-manifest-failure.json`; this successor updates all affected manifest entries. Repair successor `bd4ea8b3` CI `49094555435` passed 16 jobs with two conditional skips. Keep the prior failure; it is separate from the successful measured-source/controller and PR checks.

## H independent handoff

- H `85f0e73c` has e711 as its sole parent and changes only embedded.rs, diagnostics.rs, diagnostics/cpu.rs plus manifest. It replaces the e40/f075-dependent candidate. H25 source CI `49091616118` is verified 16 successes/2 skips; raw two-host handoff `f46e52b7` has now been independently replayed by A. No f075 combination is adopted.
- `H25_REVIEW.md` records the source/Redis 8.12 diagnostic contract review. Sample occurs after admission and before Probe start; reused cumulative CPU checkpoints remain conservative upper estimates. The 8 us age is not an error bound; J22's 1,003 us sample difference and threshold changes remain. Accurate counts, RESET and command wall timing stay required. Do not mistake approximate CPU fields for exact counters.
- H owns observation/access/usage work. J8/J12/J14 continuous-reader, exact-count and memory costs remain rejected evidence; no repeats. H J24 independent source `48417537` source CI `49093231108` passed 16/2. Both H24/H25 are qualified for combination only. Preserve its pu5 MGET/mix throughput loss and iqu 4KiB P99.9 +8.66%. H continues J26 Native variable-write/count/read controls; A continues TCP. Compare hosts within each host only, not by pooled absolute throughput or required sign agreement.

## Retained adverse history — do not rerun unchanged products

- Tracking v1 `598e95e3` / `1a6dadc9`: 372 correct, both CI 16/2, qualified only as evidence; HOLD superseded by v2. Exact files at evidence checkpoint `ce26e317`, `TRACKING_DECISION.md`/`tracking-evidence/`. Commands 4-caller GET -3.62% QPS/+4.30% CPU remains.
- H19 standalone `23008ea4` / `28317b28`: 534 correct, both CI 16/2, HOLD. `ded943d4`, `VIEW_DECISION.md`/`view-evidence/` retain Native MGET improvement and ordinary TCP GET/4KiB regression, plus Native variable-write failure. Original table files remain restored.
- Admission aggregate `15d4c566` / `ca35a1e1`: 372 correct plus four lifecycle processes, CI 16/2, HOLD. `fa5b1fea`, `ADMISSION_DECISION.md`/`admission-evidence/`. GET CPU +3.80%, post-control GET -2.93% QPS, 4KiB P99 +7.23% with AA +5.93%. Original e711 admission retained.
- Lua queue b868 HOLD; thread-only 7abb/combined f781 HOLD. First-use EVAL wall +9.60/+9.17%, CPU +45.87/+38.73%; startup-through-first +2.37/+2.18%. No savings from shifted first-use work. Previous 180-window failed AA and +94.50% same-ELF P99 remain valid, not retrospectively passed.
- Native route 871, R4 53d5476e, C9954, P5/S3/TCP26 and inner Probe experiments remain held/rejected. Parser-boundary admission retention blocks PAUSE ACK; Release-only Activity exit admits a lost wake. Do not repeat these variants. Detailed older lineage and profile receipts remain in `../resume-20261213/CHECKPOINT.md` and Git history.

## Active combination checkpoint

- `H24_H25_DECISION.md`, `h24_h25_replay.py` and `h24-h25-evidence/` record A's byte-hash/row/work replay of 2,342 raw rows (H24 840 + H25 1,224 timing windows). All 648 independently recomputed metric-cell medians and AA absolute deviations agree with H's reporter. No rerun or access to H hosts.
- A source `6e3e7b702e1b67314ed31a56c7298ca3f620c8f1` combines the existing PR production trees with exactly H24's two and H25's three production files. No f075/e40 or held A experiment. Parent remains the independently verified bd4ea8b3 checkpoint; PR remains cfade0b1 until combination review.
- Local directed checks: one CPU-window ownership/time/failure test, 23 tracking completion/lifecycle/Scope tests, one core access-age wrap/decay test, Rust formatting and diff whitespace check pass. Source CI `49096232016` passed 16 jobs with two conditional skips; exact default producer `49096232017` is running. Product/controller identities are frozen in this successor.
- Frozen combination plan: 228 TCP + 354 embedded windows, same-file AA and same-host main/parent/candidate; include Native because core source changes. Parent producer 49089967796/source9366581f has exactly PR cfade0b1's production trees. `combined-report.py` additionally reports already captured P99.9 without changing sampling. Historical reporters remain unchanged.
- Preserve H24 P64 P99.9 +8.66%, pu5 MGET/mix losses; H25 PSS/+32 B connection and sparse-call adverse CPU. No summed gains or blanket nonregression claim. Global ordinary TCP and Native variable-write acceptance still FAILS.

## Next

1. Finish exact combined default producer `49096232017` and verify its actual compiler flags and product identities.
2. The new controller pins source6e3e7b70/producer49096232017 and current-PR parent9366581f/49089967796. Run the declared 582 windows once, separately for TCP and embedded. A separate diagnostic profile uses only the new combined ELF to locate remaining default TCP costs; its instrumented timings are not acceptance data.
3. Review all combined metrics and correctness before selecting independent commits into #158. H continues J26 Native/observation work; A continues ordinary TCP root causes. No main merge, release, extra sessions or H-host use.

A is separately examining inactive tracking Read ownership cleanup in the existing integration worktree. It is not in this frozen combination. Existing ELF shows out-of-line inactive read/finish/drop calls; parent ownership tests precede any patch. No admission ordering change is selected.
