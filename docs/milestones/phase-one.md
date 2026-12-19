# Phase one · native engine and bounded Linux service

On 2026-12-02 the product owner selected `726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63` for the engineering mainline and accepted the disclosed performance regressions for this milestone. Independent production, performance and replacement qualifications retain the decisions below. Distribution remains at the existing package versions with publishing disabled.

## Source carried into main

The previous main was `306d40af3cbf2fa591ddc7735064078ce2000903`. Each row is the direct child of the preceding row, starting at that main. The original Git objects identify the frozen code, even as the mainline documentation evolves.

| Commit | What this milestone carries |
| --- | --- |
| `af3f425c13d345e168eddb91dec60ee53baee237` | Native engine baseline, frozen engineering and acceptance inputs |
| `ce9613752e4dcde5eaca050302e612e53300a7e2` | Typed engine and separate bounded inline Linux service, the [#76](https://github.com/nazozero/nazo-state/pull/76) object audited by U/V |
| `89df60b57653f0ac139e5770e752e524cf85a49d` | Bounded CLI pipe framing and durable callback admission, frozen in [#81](https://github.com/nazozero/nazo-state/pull/81) |
| `ed12cff7f682729ae020bfb4974e022b6c8030c6` | Atomic bounded MGET integration and the bounded write contract |
| `c0e4b1f21f1eb214c9b0a956e886fdca0f468d61` | Owned native atomic replacement/removal, frozen in [#83](https://github.com/nazozero/nazo-state/pull/83) |
| `726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63` | MSET and multi-key DEL dispatched as single native mutations, source tree `1f9235205e413e8b4a4ac539a1f8f5a77a0c9d0e` |

The 187-path comparison with the previous main includes the earlier retirement of standalone benchmark/experiment trees and diagnostic workflows, and the introduction of the locked acceptance workspace. Their historical contents remain accessible by commit. The milestone adds the current public documentation and regenerates its source inventory. Four entries inherited by `726dd6b3` still held the parent's digests for the service implementation, parser and their tests. G1 independently reconciled these entries. All product sources, tests, acceptance inputs, workflows and dependency locks at the milestone match the selected source. [Complete input diff](https://github.com/nazozero/nazo-state/compare/306d40af3cbf2fa591ddc7735064078ce2000903...726dd6b3df635eb7407cbf7cc44fd8f9c6a06f63) · [G1 identity reconciliation](https://github.com/nazozero/nazo-state/blob/88d9331747a3eba63f5043bc45b174a5dc8cb64c/research/77-g1/REPORT.md)

| Locked input | Identity |
| --- | --- |
| Toolchain | Rust 1.100.0, Edition 2024 |
| Workspace Cargo.lock, SHA-256 | `9f2f8c4c2ab4fe9238241bd8c7751740149c0c4383deb68b2611f48cab3e9b02` |
| Acceptance Cargo.lock, SHA-256 | `48daf4e1c457ac1ca3870fde4b193ee7eef2a1268ab0d1c6b48c34d63c24f5d7` |

## Adopted functionality and operating limits

| Surface | Available in this milestone | Operating boundary |
| --- | --- | --- |
| Native Memory | Typed owned keys/values, scoped borrowed reads, prepared reads, exact logical expiry, fixed-key transactions, dynamic atomic reads and owned batch writes. Dynamic calls accept 0–64 input positions. | The full live dataset resides in RAM. Table capacity and expired residents can consume additional memory. Physical cleanup is separate from logical expiry. |
| Native Sync | Optional checksummed WAL, per-transaction commit tickets, sync before publication, checkpoint file replacement and directory sync. Recovery rejects a complete corrupt frame and can trim an incomplete final append. | Reopen reconstructs native objects in journal order before serving. Peak RAM can include historical intermediate state and decode buffers. A legitimate value holding an exclusive OS resource can fail to reopen after two acknowledged writes, including a TTL renewal. A successful checkpoint after the renewal is a positive control. General native Sync release remains blocked. |
| Linux loopback service | One database, binary RESP2 arrays, byte-string/TTL operations, bounded CLI pipe import, Memory or synchronous persistence. MGET and DEL accept 1–63 keys. MSET accepts 1–31 pairs, uses the last value per equal key and clears the affected TTLs. | Trusted local clients and state directory. Each bulk is at most 512 KiB. An input frame or encoded MGET reply is at most 1 MiB + 4 KiB. Per-connection bounds leave dataset memory uncapped. |
| Time and scheduling | Logical expiry uses a monotonic clock during execution. Persisted deadlines are absolute, and reopen re-anchors to wall time. Commands execute inline in connection order. | With a backward wall-clock change at reopen, an old Put can become visible after a sweep. A checkpoint omitting the key removes that history. A slow sync, command or sweep can stall other peers and the maintenance timer. The 250 µs budget is checked between commands. |

The service has no dataset-wide maxmemory/eviction policy, RESP3, general collection types, scripts, MULTI/WATCH, RDB/AOF interchange, TLS/ACL, replication, failover or cluster support. The implemented String/TTL subset also has option and error-reply differences from Redis and Valkey. Coverage of Linux process termination and injected I/O errors does not establish physical device power-loss behavior. [Public API contract](native-semantics.md) · [Service implementation](../../crates/nazo-state-server/src/engine/) · [V operating limits](https://github.com/nazozero/nazo-state/blob/00944ad68d22e7819b9ef4845cfe2f5776e6f7f0/research/77-independent-audit/QUALIFICATION.md)

## Independent decisions and accepted regressions

| Review | Fixed object and outcome |
| --- | --- |
| [U final, fff67563](https://github.com/nazozero/nazo-state/blob/fff6756337cc5f4d91c8997403ef7134c0d4d9d7/research/51-frozen/final/REPORT.md) | On #76, 66 of 1,274 registered Stock runs have valid terminal receipts. One has only a start marker, 1,207 have neither marker nor terminal receipt. Physical outcomes for all 1,208 missing receipts are unknown. Zero Stock metrics reached the required five pairs. Supplemental paired panels retain their own qualifications. Three one-hour runs completed 202,500,000 operations with zero errors, including two service Memory completions after cutoff. |
| [V final, 00944ad6](https://github.com/nazozero/nazo-state/blob/00944ad68d22e7819b9ef4845cfe2f5776e6f7f0/research/77-independent-audit/QUALIFICATION.md) | On #76, V passed the declared native Memory API and bounded loopback byte service, rejected general native Sync release, and signed U's incomplete Stock closure. Two independent four-engine ACK-crash exercises each passed 12/12 process-kill/reopen cases. V rejected claims of comprehensive non-regression, leadership and direct replacement. |
| [G1, 88d93317](https://github.com/nazozero/nazo-state/blob/88d9331747a3eba63f5043bc45b174a5dc8cb64c/research/77-g1/REPORT.md) | On c0e4b1f2 and 726dd6b3, bounded native Memory writes and the MSET/DEL byte service passed their functional gates. Native Sync passed within the tested replay-constructible value scope. The exclusive-resource failure reproduced. The independent decision deferred default promotion of both increments. |

Ratios are candidate divided by the named comparator. The product owner accepts these measured trade-offs for mainline engineering. Full panel definitions and adverse repetitions remain in the three decisions above.

| Fixed panel | Observation |
| --- | --- |
| #76 native Memory, four callers, 65,536-key GET vs af3f425 | Throughput 0.8421×, CPU/op 1.2158×, P99.9 1.1350×. |
| #76 vs official Kevy Embedded 7.0.0, four callers | 65,536-key GET throughput 0.9030× and CPU/op 1.1620×. The separate 8,192-key 80/20 panel reached 1.2013× throughput and 0.9035× CPU/op. |
| G1 native, dynamic vs equivalent static two-key API | Replacement CPU/op 1.2772× and deletion 1.2878×. Both used more CPU in all six pairs, including caller-owned input construction. |
| G1 TCP service, two-key commands vs Redis 8.12.0 / Valkey 9.2.1 | MSET P95 1.1429× / 1.1329×. DEL P95 1.1601× / 1.1768×. Each comparison was adverse in all five pairs. DEL total PSS was 1.0854× / 1.1896×. |

## Verification and subsequent work

The engineering gate covers the source inventory, locked debug/release tests, release build, formatting, Clippy, Rust documentation and doctests, the acceptance harness and existing fault regressions. Linux regressions exercise listener admission, directory sync failure/retry and bounded WAL writes at failure and crash boundaries. The milestone PR and its associated Actions runs record the checks against the integrated tree. The original U/V performance campaign remains closed.

C's [#86 native performance work](https://github.com/nazozero/nazo-state/issues/86) continues on its independent baseline and research branch. The [#85 small-batch experiment](https://github.com/nazozero/nazo-state/pull/85) at `cded33234dc02859ab15c728389f0b848d85e120` remains a separate frozen comparison. Future production qualification still needs a recovery contract and implementation that can reopen the exclusive-resource history, capacity evidence for resident state and recovery, and comparable evidence for ordinary reads, batched writes and service tail latency. Each future candidate requires its own source identity and qualification.
