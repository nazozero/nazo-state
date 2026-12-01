# V independent audit of U service comparator receipts

The candidate is PR #76's frozen ce961375. The internal W2 comparator and W3 baseline use fc14d56a's review release ELF d7be8885…; W1 used an independently identified static artifact. W2/W3 use F's ce961375 release ELF 0fbfb64d…. The official comparison binaries here are fresh and distinct from the existing binaries used in V's protocol-correctness differential.

## Evidence

- `references.json` binds the fresh official checkout commits and tree IDs, all 1,961 Redis and 2,061 Valkey tracked-file SHA-256 values checked against U's reference-build.json, and the actual linked executables' full-file SHA-256. Redis is 8.12.0 at 215f2e33; Valkey is 9.2.1 at d1a55172; each used make -j4 BUILD_TLS=no.
- `blocks.json` enumerates every planned W2/internal, W2/external and W3 block. Each completed block has a SHA-256 of its JSONL. `paired.csv` contains candidate/reference ratios by repetition, preserves adverse repetitions, and reports a median only when all six planned pairs for that metric are present. `sample-identities.json` binds the raw decoded W3 RTT vectors; each accepted 100,000-sample window separately passed decompressed-length, compressed and decompressed hash, maximum and exact integer rank checks for P95, P99 and P99.9.
- `resource-review.json` reconstructs open-admission and two-cycle resource exercises independently from the driver counts and phase records. Short admissions, the one-hour experiments, the fixed-depth W2/W3 passes and the remote open-arrival campaign use different workloads and CPU budgets.
- `wire_review.py U_WORKSPACE OUTPUT` and `resource_review.py U_WORKSPACE` operate on U's stored receipts. `open_review.py EXTRACTED_ARTIFACT_RUN` reconstructs the additional GitHub Actions scheduled-arrival release from the five per-role HDR bucket vectors and equal-completed-work plan. A script present in this directory establishes no completed run by itself.

## Contracts and limits

W2 compares serial successful 64-byte SETs or a four-GET/one-SET stream on identical 32-key traces. Memory uses 81,920 commands at pipeline depth 32. Sync uses 2,560 commands at depth one. Every ACK and GET is checked, and clean reopen checks the 32 keys. In the all-SET window each key receives an even number of alternating updates (2,560 Memory or 80 Sync). Final values equal initialized values. That oracle would not by itself distinguish a failure that omitted even many intermediate state changes; counters are verified command replies, not observed internal mutations or counted fsyncs. The mixed stream also validates intermediate GET values. W2 reports completed calls as its CPU and capacity denominator, with separate generation and lifecycle ledgers. It provides no request latency samples.

W3 compares supported GET and one-/two-key EXISTS on one loopback connection, with 64 of 128 keys present. Sync describes the open and seeded backend, and timed requests are all reads. The depth-32 throughput window has 262,144 responses per case. The depth-one RTT window has 100,000 checked complete responses per case. Fresh server processes separate capacity and RTT. No server-internal timestamp was measured. Across six orders the candidate precedes each comparator three times. Closed-loop fixed work does not impose a scheduled arrival rate. No Redis or Valkey feature outside these commands is measured. Official AOF/always, clean reopen and a matched command stream qualify specific response contracts; they cannot establish matching prepublication, error/uncertainty or physical-power-failure semantics.

In W2 and W3 the driver PID is shared by the different arms in the same block. Per-arm client process HWM would inherit earlier client activity and is excluded from paired peak reporting. Before/after RSS/PSS are snapshots; W3 RTT's after snapshot occurs after sorting/compressing the raw data, and includes observer allocations. Server VmHWM is cumulative across earlier cases in that server. Lifecycle CPU/time includes generation, checks, cleanup and Sync reopen in separate ledgers. The guest CPU allowance is fixed for these runs and physical exclusivity is unverified.

The two-cycle resource exercise used one process per mode. Each verified 256 replies × 512 KiB and 20,000 ordinary GETs. Memory/Sync completed 19,998/19,999 by cutoff and drained the rest with no drops. The listener FD count returned to 5/8 respectively; observed server PSS changed from 720 to 862 KiB / 665 to 854 KiB. The final same-process socket inventory, queues and descriptors support recovery for this finite exercise. Each ordinary window had 4,000 samples, insufficient for P99.9. No competitor served this exercise. The role CPU denominator is 20,262 completed commands including control traffic, and observer-inclusive CPU is reported separately. Earlier failed admissions remain in the review.

Remote arrivals are five separate triplets per mode/rate, six seconds, four active worker sockets and no idle peers, one producer and two worker CPUs alongside a server CPU. Read and write role counts, primary client/server CPU, producer CPU as a subset, cutoff and drain populations are distinct. A zero-drop pair is required before paired response-time or CPU comparison; a large successful population after substantial rejection cannot substitute. A single /proc tick is a sizeable fraction of CPU in a short/low-rate cell. The scheduled-to-validated-reply measure comprises producer lateness, producer-to-worker FIFO wait, encoding and observed TCP request time. These stages do not partition server execution from scheduling or storage. The original frozen full stock matrix also includes native-versus-network adapters; only the same-wire panels above answer the common-deployment comparison.

The separate pressure jobs use one Memory server process per arm/repetition, a 51-second 2,000/s probe, 65,536 common-deadline 256-byte values, or a maximum-rate client reading a 512 KiB value. Five repetitions are planned. `pressure_review.py EXTRACTED_RUN` checks every role count and the eight retained worst timestamps. The pressure driver keeps summaries and eight extremes; exact quantile order statistics cannot be independently reconstructed from full samples here. Its per-process order statistic uses zero-based floor(n × q), one rank above nearest rank when n × q is an integer. Final EXISTS checks the first 63 expiry keys. Whole-table physical reclaim is not counted. For a competing large-value client, its completed commands and verified bytes must match along with the foreground probe before comparing full-workload CPU or ranking equal-work tails.

## Matched scheduled arrivals

Both archives of Actions run 46690363562 (workflow commit cf744dcf) were downloaded and checked against GitHub's SHA-256. The V audit decoded every retained HDR for 60 Memory and 45 Sync processes, recomputed each rank, reconciled the per-role buckets to the aggregate, and compared live ELF hashes to the declared binary for each arm. The candidate's live ELF is 3af94970… on both runners; the two official builds in each mode have individual identities. The remote reference tracked-source hashes also agreed with the separate local fresh official reference build. See open-artifacts.json, open-memory.json and open-sync.json. Primary comparison is candidate/reference, same mode/rate/rep, with five zero-drop matched pairs required for a cell-level conclusion.

| Mode and offered rate | Comparison | Median ratios using matching repetitions |
|---|---|---|
| Memory, 60k/s | Redis | Read scheduled-to-validated-reply P99.9 1.442; write P99.9 lacks 100,000 observations per process. |
| Memory, 120k/s | Redis | Read/write P99 0.386/0.433; P99.9 1.191/1.234. Every matched role window meets its P99.9 population gate. |
| Memory, 120k/s | Valkey | Read/write P99 0.505/0.526; P99.9 1.457/1.415. |
| Memory, 240k/s | Redis and Valkey | All five repetitions rejected some work in each arm. Rejections across five independent runs total 556,695 Nazo, 1,227,491 Redis and 1,350,323 Valkey of 7,200,000 offered per arm. No equal-work CPU/latency ratios. |
| Sync, 250/s | Valkey | Write P99 1.121. The service CPU record is only 7–9 ticks across arms. |
| Sync, 2k/s | Valkey | Read P99 1.128. |

Sync role windows at all three rates fall below 100,000. For 120k/s Memory, the five matched Nazo/Redis read P99.9 ratios were 6.122, 1.191, 0.066, 1.025 and 4.299. Dividing the two separate arm medians would reverse the decision in this case. Trace span attribution at the engine/scheduler/storage level remains unavailable.

U subsequently added an untimed four-arm Sync control after recognizing W2's even-cycle state issue. V independently recomputed both generations of 32 distinct 64-byte payloads, verified their expected aggregate digests and audited four runs reporting 64 SET ACKs, 64 immediate reads and 32 correct replacement values after reopen. `w2-distinct-reopen.json` binds the receipt and fixture. This improves clean-reopen evidence; the original timed windows, their final-state ambiguity and independent crash requirements remain as recorded.

## Matched writes

The 24 original W2 JSONL blocks matched the files in U's immutable e392e671 commit. V compared 756 published individual ratios and medians and 12 role denominators against the separate reconstruction. Each row below has six candidate/reference pairs. Total CPU/op includes both client and service in the measured window.

| Mode | Command stream | Versus Redis throughput / total CPU | Versus Valkey throughput / total CPU |
|---|---|---:|---:|
| Memory | Replacing SET | 1.579 / 0.636 | 1.876 / 0.536 |
| Memory | 80% GET, 20% SET | 1.626 / 0.624 | 2.064 / 0.478 |
| Sync | Replacing SET | 1.130 / 0.752 | 1.070 / 0.823 |
| Sync | 80% GET, 20% SET | 1.028 / 0.887 | 1.047 / 0.920 |

All six external Memory throughput pairs favored the candidate in these workloads. Each external Sync mixed comparison retains an unfavorable total-CPU repetition. The separate internal fc14d56a comparison for Memory SET observed client RSS/PSS above the 1.05 review threshold along with favorable median rate and total CPU. These client snapshots also include the precomputed Python request/response buffers. paired.csv and full-cell-summary.csv keep the metric ratios and adverse repetitions; the W2 pass contains no measured P95/P99/P99.9.

## Concentrated expiry and large-response interference

Both pressure archives from Actions run 46691705160, workflow commit 7aa3044f, passed SHA-256 checks. The original five runs for each arm and condition were present. The plan binds the launch executable paths and contents; these pressure rows do not perform fresh per-PID executable hashing. See pressure-artifacts.json, pressure-large.json and pressure-expiry.json. Five matched comparisons are available for idle, persistent-key and expiry controls. Each foreground client completed 102,000 GETs. P99.9 below means the ratio of the retained per-process summaries.

| Condition | Nazo/Redis scheduled-response P99 / P99.9 | Nazo/Valkey P99 / P99.9 |
|---|---:|---:|
| Idle service | 0.836 / 1.246 | 0.880 / 1.183 |
| 65,536 persistent keys | 0.947 / 1.100418 | 0.926 / 1.290 |
| 65,536 keys with common absolute expiry | 0.864 / 0.744 | 0.850 / 0.726 |
| Competing 512 KiB reader | 0 of 5 pairs matched both work counts | 0 of 5 pairs matched both work counts |

In the large-reader windows the candidate served 363,807–368,516 verified large responses per run, Redis 363,217–365,570, Valkey 393,560–403,154. Foreground probes incurred no drops in these runs. Different completed background workloads preclude a fixed-workload ranking. The pinned expiry control checks logical absence on the first 63 keys. Hardware attribution and whole-table physical release remain outside these receipts.

## Matched reads

V retained U's 15 original W3 archive objects in commit `2bd836be4afc6964aa883554c7f8f07d1cdbd358`. Each remote Git blob matches the corresponding object listed in `w3-archive.json`. The twelve round archives contain 24 raw JSONL receipts and 144 RTT sample files, all matched against the records used for recalculation. [Immutable W3 originals](https://github.com/nazozero/nazo-state/tree/2bd836be4afc6964aa883554c7f8f07d1cdbd358/research/77-independent-audit/performance/comparators/w3-raw)

All 24 W3 blocks passed the raw receipt checks. They contain 96 fresh servers and 144 RTT windows × 100,000 actual samples. V decoded and sorted every window, and checked 2,646 published ratios/medians against the independent computation. In six matched pairs, the candidate's read-capacity throughput ratios against official Redis/Valkey range from 1.337 to 1.629 over the three commands and two modes. These specific deployments use one loopback client and preencoded requests.

Memory single-key EXISTS regressed against the actual fc14 baseline in both observer modes. At depth 32 the candidate's throughput, server CPU/op and total CPU/op ratios were 0.910, 1.105 and 1.075. At depth one the ratios were 0.894, 1.102 and 1.114; P95 was 1.129. On the same W3 depth-32 Memory EXISTS workload, its throughput beat Redis and Valkey in all six rounds. Against actual fc14 the W3 Sync GET capacity throughput and server CPU/op ratios were 0.998 and 0.991, and the separate depth-one RTT P99.9 was 1.053. Different ELF pairings, window lengths, offered loads and resource divisions remain attributable to the actual run.
