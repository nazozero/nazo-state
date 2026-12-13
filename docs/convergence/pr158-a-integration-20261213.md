# Session A selective integration — acceptance remains open

Actual preparation: 2026-12-13 03:25:54 UTC. Target PR158; no main merge or release.

## Exact sources and decisions

- Starting PR `1f146de293fc478e190aad1dd33cf4fe2500e68b`; main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
- Product matches reviewed A prefix `18137706cdd54e421bd93990824fe7fddc9f59ed`: src `a4387d5361a698272c43b8545a69048b13a14a55`, crates `a173ab062fb6e169a6678993f2c1388a76a85377`.
- Selected tracking `a2fd93cd`; guarded-write H3 and explicit H leaves frozen in `450bfe8f`; LRU/error repair `f1820c6`; finishing admission `24300c1` with test-only minimal fixture repair `18137706`. Research workflows/history are not imported.
- Original H3 core is `493ae079..5049a249 -- src`. Qualified observation leaves are `e86b85c3`, `bff10726`, `a27a8ce1`, `e139d8c6`, `734efbe8`, and only client clock files of `82ad8287`; LRU `3384bffb` access.rs only. No API change or H branch mutation.
- New Memory::put routing candidate `8717916322f0ca2ccafd86ce6734635bdac8ad38` is excluded pending separate default-release pairing against181377.

## Evidence / retained negatives

- Evidence tree `87179163:research/pr158-session-a/resume-20261213/`: tracking, integration-freeze, refinement, wire-verification, finishing and native-route receipts; complete raw fixed windows under `ci-49057720154/`; full inherited decisions in CHECKPOINT.md and earlier44720d51 checkpoint.
- Tracking: original2passed/4failed; repaired21/21. Queued ON, OFF, poisoned/discarded/aborted MULTI, Lua, generation and unwind ownership retained.
- f182 correctness49051992517:16 selected jobs passed,2 conditional skipped. Wire2940/2940 with Redis8.12.0, Memory/Write/Sync and RESP2/3; dev-profile correctness only. Previous6 unknown-MULTI error mismatches retained.
- Finishing: original4/4 counterexamples cleared the owner's transition; repaired264/264 library tests. First24300 CI had15 passed and one minimal fixture compile failure; test encoder corrected without widening production features, minimal2/2 pass. Independent871 candidate default/minimal/release correctness passed; remaining capability jobs pending at preparation.
- Stable actual default release49057720154: all180 TCP+354 API windows correct. TCP AA medians−0.59..+0.87%; API−2.15..+3.99%. Retain all P99/CPU/PSS/sign results. Local AA8–46% panel is rejected and retained separately.
- f182 vs original PR: four-caller Native fixed SET+130.21% throughput/−55.79% CPU; Commands GET/SET/MGET/mix+6.27/+51.25/+101.63/+20.07%; TCP SET+11.20%/−9.43% CPU. Independent gains are not summed.
- Still unacceptable vs main: TCP16/P16 GET/SET/MGET/mix−39.87/−43.14/−39.58/−41.61% throughput; Native4 variable SET−62.13%/+174.70% CPU. Finishing repair is not represented by f182 timings.
- R4/C combinations, H4/H5/J6/J8/tally, NativeN, parser-boundary Activity retention and sticky admission summary remain HOLD/rejected under their original counterexamples. No adverse evidence is revoked.

## Next owner/action

A continues shared architecture, default-release attribution and selective integration. H alone owns sq6, observation/access/usage experiments and its branch. Preserve exact counters/RESET, permission, expiry, atomicity, durability and ACK semantics. Build181377 and871 separately; decide routing only from controlled paired windows and same-ELF AA. Resolve remaining TCP and variable-write gaps; this checkpoint does not declare final acceptance.
