# Session C: consuming RESP3 spans, mechanism and product CI

## Current decision

Candidate **bd9a93a2b9c418c7b01f10509bed8353014eb69e** has passed its exact-source allocation/correctness study and ordinary product CI. It is ready for the separately frozen full-service TCP study; **it is not yet a service performance result or an adopted change**.

| Source or run | Identity and scope |
|---|---|
| Original product | 3207c15d75d926846fde6d3e368d4de81a4dca3d |
| Prior independent-span candidate, still held | 3226f1cd42d45da09893312179d9f5096c01143a |
| Consuming study | f736bcfcaf9d9dad07dc2c302a8d5978db6c68e0 / tree aaa5dbfe92d73d23117582ee217ccb71cada581b |
| [Mechanism run 48813523574](https://github.com/nazozero/nazo-state/actions/runs/48813523574) | completed_mechanism_gate, exit 0 |
| Product branch | perf/pr158-c-resp3-reuse-20261211 |
| Product | bd9a93a2b9c418c7b01f10509bed8353014eb69e / tree 7bceb45e6f7037e1f493b13661f780ddec0ac77c |
| [Product CI 48815056296](https://github.com/nazozero/nazo-state/actions/runs/48815056296) | SUCCESS at 2026-12-11 15:44:23 UTC; correctness and release ran, two other jobs skipped |

The complete candidate codec has SHA256 `bc28fbdc4c420ddb0288f6438815218ff77302cc097542096f03431f165cb2ea`, exactly matching the measured shrunk module. Relative to 3226, only normalization ownership and its source-manifest entry change. Relative to the original product, the complete change remains private codec normalization, Connection's removal of its second parser, and source registration. Shared Engine/pipeline/storage interfaces are unchanged.

## Mechanism and its counterexample control

The encoder already knows argument payload ranges. The service now consumes the decoded Frame vector through safe Rust collection into spans, then shrinks the successful result. The public wire-normalization API still uses its plain loop and creates no span vector. Full decode/build, argument validation, encoder error order and limits remain covered by the complete parent oracle.

The unshrunk variant is retained as a counterexample control. Current observed layout is Frame 32 bytes/alignment 8 and span 16 bytes/alignment 8. Consuming collection reused the input allocation in all 42 successful paths, so its unsized-to-length capacity represented twice the original Frame capacity. Leaving that capacity alive would transfer cost into the ready command.

| Raw requested-layout observation | Shrunk candidate | Unshrunk control |
|---|---|---|
| 44 paired lifecycle peaks | 44 equal; none higher | 44 equal |
| Ready-command live bytes | 30 lower, 14 equal | 42 higher, 2 equal; maximum +16 MiB |
| Allocation + reallocation calls | 30 lower, 14 equal; maximum reduction 18 | 42 lower, 2 equal |
| Six separate error/drop pairs | Peak, ready and calls equal; complete release | Same |

For the 65-argument/64 KiB, 513-argument/1 MiB and 4,096-argument/1 MiB cases, candidate peaks are respectively **138,566 / 2,154,828 / 2,228,558 B**, exactly the original values. The prior 3226 increases of 2/16/64 KiB have been removed. Ready bytes fall by 1,008 and 8,176 B in the first two; the third ties while its allocation/reallocation calls fall by ten.

Shrinking has a measured cost: compared with the unshrunk variant, each of the 42 successful paths adds exactly one realloc request. Twelve small-request paths replace an allocation with that reallocation, so their combined call count only ties the original. Equal addresses do not prove that allocator work or internal copying is absent. Payloads are still materialized in the normalized wire. No CPU, RSS, allocator usable-size, internal realloc-overlap or OOM-cost improvement is claimed from this probe.

## What was actually checked

The original counting probe is unchanged. Both variants together have 528 original ledger rows, 88 separate layout rows and 72 separate error rows. Each variant ran 26 exact tests: **52 invocations, 26 unique test names**, not 52 distinct tests. Repeated parent records are deterministic controls, not independent statistical samples. Small inputs whose step exceeds input length are not called fragmented observations.

Independent code recomputed raw lifetimes, allocations, geometry, errors and the decision without importing study analyzers. It also checked 97 command receipts, all 382 internally indexed artifact files, exact test invocations and complete source/registry identities. Its audit SHA256 is `1dc1ffff51b30af3d86fd9d6b0b929509c9d5fc3992e46d1d52678ac83315008`.

The mechanism uses one real eight-feature O0 core, O0 complete-module tests and O3 probes. Core LTO/CGU is configuration evidence, not verbose rustc evidence. Error-ready is the probe's explicit decoder-release checkpoint, not the TCP error-response time. ELF/rlib/dependency binary bodies are excluded from that original artifact.

Product CI separately ran full workspace correctness and release checks with the exact product codec. Its release is **ThinLTO plus service CGU128 override**, not default service CGU1. Both complete logs and unchanged Cargo/workflow source snapshots are retained. The three span/encoder tests have actual successful log lines. This product CI does not replace the forthcoming full-service/profile/TCP gates.

## Complete archive

`resp3-reuse-evidence-20261211.tar.xz` preserves **23 files / 2,965,758 uncompressed bytes**, including the exact original run ZIP, complete mechanism and product-CI logs, API metadata, all independent audit code/data, and preparation receipts. It is 902,008 bytes with SHA256:

`a8ef539ecfb2f47406fa10d8076cdd6033f472d98f1f0fbb1fe93ab2dcb3e3f3`

The inner original ZIP is 1,247,084 bytes, SHA256 `ceaf5bff7e5a1f0c19d1d5dc64ab33c15d7b35794d0e7687f21773802237e297`; all 383 members passed CRC. Run `python3 verify_evidence.py` here to verify every outer member and browsing copy without executing archived code. Full per-stage tables remain in the archive.

`mechanism-report.md` is the unchanged mechanism handoff report, written while product CI was still running. `product-ci-review.json` and the added product-CI archive records establish the later success. This preserves observation times rather than rewriting earlier reports.

The next panel retains all 24 planned cells and adds two pre-execution capacity-boundary controls: attribute MGET n63 versus n64 and combined MGET n511 versus n512. It therefore has 26 cells / 624 measured windows / 12 functional windows, unchanged six A/A and six A/B pairs, at least three seconds and 1,000 batches per client. No TCP performance execution has occurred at this evidence checkpoint. Prior framing and 3226 negatives remain unchanged in their earlier evidence directories.
