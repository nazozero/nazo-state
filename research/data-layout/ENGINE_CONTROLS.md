# Full-engine reference screen

**All 108 trials completed with zero operation errors and all recorded invariants passed.** These results measure the unchanged Nazo baseline, Kevy Embedded 7.0.0 and Valkey 9.2.1. None of the page or rank candidates is integrated into these engines; this screen establishes reference behavior and does not measure a candidate's engine-level improvement.

The recorded baseline is [`306d40af3cbf2fa591ddc7735064078ce2000903`](https://github.com/nazozero/nazo-state/tree/306d40af3cbf2fa591ddc7735064078ce2000903). All three engines use the existing repository harness and its memory-only workload contracts.

## Configuration and calculation

- Rust **1.100.0**, compiler commit `0ef1bc386059596dada8fb65b50425aab2ea637a`.
- Three repetitions of six workloads, at one and four client threads, for each engine: **36 cells, 108 trials**.
- Each trial warms up for **0.25 seconds** and measures for **1 second**, including any final in-flight completion in the recorded elapsed interval.
- **65,536 possible 16-byte keys**; byte scenarios use 64-byte payloads. Integer scenarios use Nazo native `i64` and reference numeric-string operations; their CSV `payload=64` is a configuration field, not the integer value size.
- Both embedded engines use **256 shards**. Valkey uses a real loopback server, **pipeline 1** and **one I/O thread**. Client, engine and owned server processes share CPU affinity **0–7**.
- Latency is randomly sampled approximately once per 64 operations. RSS/PSS is sampled approximately every 100 ms. Valkey resource totals include both the client process and server.
- Each summary uses the median of its three trial rates. Ranges are the smallest and largest trial results. Sampled P99 is the median of three per-trial P99 values, not a pooled histogram or a confidence interval.

Sources: [raw trial aggregates](results/engine-controls.csv), [frozen manifest](results/engine-controls.manifest.json), [36-cell numerical summary](results/engine-controls-summary.csv), [harness contracts](../../benchmarks/README.md), [host observations](provenance/host.json).

## Throughput: 1 client thread

Logical operations per second: **median (minimum–maximum trial)**, rounded to the nearest operation.

| Workload | Nazo baseline | Kevy Embedded | Valkey |
| --- | ---: | ---: | ---: |
| Byte hit | 5,549,734 (5,172,250–6,322,365) | 6,072,034 (3,784,790–6,475,555) | 21,763 (15,322–27,041) |
| Live-TTL byte hit | 4,289,249 (3,937,842–4,772,713) | 4,587,094 (3,535,752–4,638,686) | 24,025 (19,461–25,362) |
| Existing byte overwrite | 5,651,926 (5,317,394–6,079,918) | 3,976,232 (3,750,691–4,225,707) | 19,539 (17,603–20,626) |
| Atomic integer increment | 9,120,920 (8,776,050–9,586,809) | 5,279,166 (5,047,961–5,555,360) | 26,969 (18,496–29,032) |
| NX claim / winner release | 5,888,101 (5,470,950–6,834,809) | 4,254,260 (2,625,300–4,300,072) | 10,308 (9,326–13,324) |
| Isolated two-key +1 / −1 | 4,231,236 (4,140,647–4,476,766) | 158,038 (153,706–161,873) | 18,503 (17,892–19,070) |

## Throughput: 4 client threads

Logical operations per second: **median (minimum–maximum trial)**, rounded to the nearest operation.

| Workload | Nazo baseline | Kevy Embedded | Valkey |
| --- | ---: | ---: | ---: |
| Byte hit | 15,024,976 (10,783,970–15,126,636) | 18,643,899 (17,958,683–18,778,263) | 60,600 (53,156–65,278) |
| Live-TTL byte hit | 12,900,374 (12,865,852–13,702,181) | 13,727,489 (13,470,233–14,635,284) | 51,945 (50,203–66,634) |
| Existing byte overwrite | 8,630,581 (8,287,066–11,096,155) | 5,799,966 (5,452,458–6,246,318) | 50,628 (50,232–62,365) |
| Atomic integer increment | 9,569,615 (9,114,803–11,348,296) | 6,701,640 (6,358,217–6,856,053) | 54,624 (54,221–67,001) |
| NX claim / winner release | 6,025,050 (5,821,194–7,103,989) | 6,323,541 (1,959,166–6,471,864) | 25,933 (22,622–30,911) |
| Isolated two-key +1 / −1 | 5,151,477 (4,580,728–5,639,988) | 64,538 (62,506–64,972) | 45,082 (41,556–46,362) |

## Sampled latency

Median of the three sampled P99 values, in **microseconds**. The short trials and sampled tails describe this run; they do not establish long-duration tail behavior.

| Workload | Clients | Nazo baseline | Kevy Embedded | Valkey |
| --- | ---: | ---: | ---: | ---: |
| Byte hit | 1 | 0.295 | 0.381 | 271.871 |
| Byte hit | 4 | 0.510 | 0.425 | 254.335 |
| Live-TTL byte hit | 1 | 0.413 | 0.424 | 164.351 |
| Live-TTL byte hit | 4 | 0.426 | 0.478 | 305.151 |
| Existing byte overwrite | 1 | 0.331 | 0.474 | 189.567 |
| Existing byte overwrite | 4 | 0.801 | 1.240 | 237.567 |
| Atomic integer increment | 1 | 0.212 | 0.357 | 200.959 |
| Atomic integer increment | 4 | 0.737 | 1.052 | 246.015 |
| NX claim / winner release | 1 | 0.259 | 0.305 | 419.583 |
| NX claim / winner release | 4 | 1.212 | 1.500 | 395.263 |
| Isolated two-key +1 / −1 | 1 | 0.317 | 32.991 | 252.671 |
| Isolated two-key +1 / −1 | 4 | 1.404 | 720.383 | 282.623 |

Per-trial latency sample counts range from **159 to 293,482**. The raw data preserves sample counts and sampled P99.9/max; small sample populations cannot provide a stable extreme-tail ranking.

## Resource envelope

These ranges span all six workloads and three repetitions for the specified engine/client count. They are an observed envelope, not a single-workload comparison. CPU is mean consumed cores within each trial; memory is the range of each trial's sampled peak, converted from KiB to MiB. Per-workload ranges are retained in the numerical summary.

| Engine | Clients | CPU cores, range | Sampled peak RSS, MiB | Sampled peak PSS, MiB |
| --- | ---: | ---: | ---: | ---: |
| Nazo baseline | 1 | 0.91–1.01 | 9.43–16.50 | 8.73–15.81 |
| Nazo baseline | 4 | 3.11–4.01 | 9.81–16.99 | 9.11–16.29 |
| Kevy Embedded | 1 | 0.99–1.01 | 4.46–17.71 | 3.76–17.02 |
| Kevy Embedded | 4 | 1.20–4.00 | 4.95–18.14 | 4.25–17.44 |
| Valkey | 1 | 0.78–0.84 | 9.97–22.80 | 8.35–21.18 |
| Valkey | 4 | 1.46–1.62 | 10.42–23.21 | 8.79–21.59 |

## What the comparisons support

Kevy's median read and live-TTL read throughput exceeds the Nazo baseline at both client counts in this screen. Nazo's median overwrite, integer-increment and successful-pair-transaction throughput is higher. NX ordering changes with client count: Nazo is higher with one client, Kevy with four. The trial ranges remain part of each comparison; these observations are not a universal ranking.

The large transaction gap has an explicit implementation distinction: with 256 shards, the Kevy adapter calls `atomic_all_shards`, whereas Nazo locks the affected transaction shards. The benchmark does not quantify how much of the observed gap is caused by that difference. The tested contract is the successful isolated +1/−1 path on valid existing integers, not identical failure/rollback behavior. [Kevy adapter](../../benchmarks/src/kevy_reference.rs), [Nazo and Valkey operations](../../benchmarks/src/backend.rs).

Valkey's rates include synchronous protocol and loopback transport with one outstanding request per client. They are not a Valkey capacity ceiling and do not isolate data-structure cost. No pipelined or server-side batched capacity result was measured in this screen.

The embedded byte-read APIs borrow the payload; Valkey transfers a reply that the client parses. All three consume payload length and its first/last bytes. Live-TTL reads have an approximately one-hour expiry margin and therefore test live deadline checks, not a heavy expiry/reclamation workload. Overwrites replace an existing byte value through each engine's existing public API. [Workload definitions](../../benchmarks/src/main.rs), [measurement loop](../../benchmarks/src/runner.rs).

## NX and recomputed correctness checks

An NX logical operation includes the claim attempt and, for a winner, its GETDEL release. Rejected claims are successful decisions, not errors. The main throughput tables count both outcomes; the following table separates successful claims from rejections.

| Engine | Clients | Median successful claims/s | Maximum rejection percentage in a trial |
| --- | ---: | ---: | ---: |
| Nazo baseline | 1 | 5,888,101 | 0.000000% |
| Nazo baseline | 4 | 6,025,005 | 0.001253% |
| Kevy Embedded | 1 | 4,254,260 | 0.000000% |
| Kevy Embedded | 4 | 6,323,506 | 0.000834% |
| Valkey | 1 | 10,308 | 0.000000% |
| Valkey | 4 | 25,932 | 0.004420% |

The analysis recomputes all of the following from the retained aggregates:

- Complete ordered coverage of the manifest's 108 randomized jobs, with exactly repetitions 0, 1 and 2 in every cell.
- Frozen source fingerprints, baseline equality for production/harness files, Rust/Kevy/Valkey versions and the recorded workload/timing settings.
- Every rate equals successful operations divided by the recorded elapsed interval; attempted equals successful, errors are zero, and sampled quantiles are monotone.
- Byte-read checksums equal `successful * 304` modulo 2^64; NX checksums equal `claimed * 304`, and `claimed + rejected == successful`. All single-client NX trials have zero rejections.
- All 18 increment trials satisfy `integer_sum_after - integer_sum_before == successful`; all 18 transaction trials preserve the total integer sum.
- All recorded RSS/PSS/CPU values are present, finite where applicable and nonnegative; each sampled PSS peak is no larger than its corresponding RSS peak.

These aggregate checks verify the stated observations. Sum preservation alone is not a linearizability proof, and no crashes, durable commits or long-duration stability were tested here.

## Reproduction and provenance

From `research/data-layout`, recompute the summary and this document without running any engines:

```bash
python3 analysis/engine_summary.py
```

Use `--verify-local-binaries` when the original manifest executable paths are present to verify their recorded hashes as well. The analysis leaves the raw CSV unchanged. Full executable hashes and source fingerprints are retained in the input manifest.

- Raw CSV SHA-256: `50f62ee2d8f23fbdebdeeac05b496dd2b8b34f9d049dffc0004c80327cc1a16a`.
- Input manifest SHA-256: `59623704c6c0b7f58d27711c65a45fd154d763067cc3c05fea78aa87adcad2fd`.
- Benchmark binary SHA-256: `b70175ef02149a78c963c55931a93ef4ea09ca293932072563caaf1fc90b5fa0`.
- Valkey server SHA-256: `8cc017f08079d4561883d5e6bf5302f85e22ec420c9456dd659776a881db4937`.
