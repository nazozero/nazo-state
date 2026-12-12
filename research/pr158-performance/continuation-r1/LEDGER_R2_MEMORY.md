# Plain publication ledger r2 — independent Memory panel audit

## Result

All 216 rows, 378 client summaries/histograms and 135 TCP server lifecycles pass this independent evidence replay. The 72 paired comparisons (432 metric records) exactly reproduce paired-summary.json within floating-point rounding. This establishes the retained measurement and arithmetic contract; **it does not establish Pareto dominance or authorize adoption**. No product process, compiler, or large ELF rehash was run.

The candidate is a6b50a4ee2f6fd0e8b1ab7073cc27a5addbe2697 against the two observations of the same bbf4bf8bc3e8bc0b1d346f44b79352cefddc9c68 parent ELF. It is not a measurement of the newer PR head. The experiment covers Memory only: 9 Native, 9 TCP and 6 TCP4 cases, each with 3 blocks × p0/c0/p1.

## Findings that must remain visible

- Native SET, HASH50, mixed50, NXfail and queue8 beat both parent observations for throughput and CPU in all three blocks. This is useful local evidence, not a global result.
- TCP queue8192 CPU/op is worse than both parents in all three blocks: +2.09% to +12.10% across the six individual comparisons. Its pooled batch P99 improves in all three blocks; that improvement does not cancel the CPU cost. Throughput is below both parents in blocks 1 and 2.
- TCP4 SET P99 is worse than both parents in all three blocks, from +0.216% to +17.975%. Throughput/CPU are mixed. TCP4 GET loses throughput and CPU to both parents in blocks 1 and 2.
- Native queue8192 block 1 loses throughput to both parents and its batch P99 is +84.86% / +96.39%, while its CPU lies between the parent observations. The favorable other two blocks cannot erase that cell.
- Parent A/A dispersion is substantial. Native P99 reaches 2.179× between the same ELF observations; TCP throughput reaches 1.383× and TCP CPU/op 1.337×. Three blocks cannot support a precise causal or significance claim. All orientations and individual-parent comparisons are retained below and in the CSV.

## Retained numerical and lifecycle checks

An independent stdlib script reads the actual histogram text and driver protocol/exit files, verifies each histogram body against its saved size/SHA, sums bin counts, reconstructs nearest-rank client and pooled p50/p99, recomputes commands/seconds, and recomputes CPU/op from the retained numeric process samples. It does not import or invoke the supplied runner or verifier. Actual server argv, readiness stdout, CPU affinity, connection limit, controlled cleanup and waited exit records are checked for all 135 launches. All 378 clients exited 0 after their reply/final-state assertions; server -9 exits are the recorded deliberate cleanup after measurement, not client test failures.

The independent sum is 607,457,792 declared commands and 34,720,933 histogram batches; raw histogram files total 3,979,443 bytes. Every client ran at least 0.500000177 s and at least 4,350 batches. No reopen was performed because all modes are Memory.

Binary paths, sizes and the p0/p1 same-inode relationship were stat-checked. The previously captured ELF body hashes were not rehashed here. Source/artifact provenance remains the prior normal-build audit; this replay independently checks measurements, not a fresh compilation.

## Sample and comparison definitions

- Throughput: single-client commands divided by driver-recorded seconds. TCP4 uses total commands divided by the original coordinator wall interval; independent raw monotonic endpoints were not saved.
- P99: nearest-rank latency of a complete timed batch. TCP4 pools all four raw histograms. It is not per-command latency and not the average of four client P99 values.
- CPU/op: Native includes the driver and histogram work. TCP/TCP4 covers the server process only, excluding client CPU. Numeric before/after samples are retained, not separate original /proc text.
- Push times a reset DEL plus 32 LPUSH but preserves the original denominator 32. Queue batches contain 64 operations; scalar batches 16.
- Dataset: configured 64 keys per client, 8-byte scalar keys and 32-byte values, with original TCP4 namespacing and list population. There is one client for Native/TCP and four for TCP4.
- RSS/PSS are the after-barrier numeric process samples. VmHWM is process-lifetime high-water memory, including startup. These are neither allocation counts nor isolated measurement-window peaks.
- Per block, C/parent means C/sqrt(P0×P1). Each case summary below geometrically averages its three block ratios; it is descriptive, not an uncertainty estimate. No surface/workload is pooled into a global score.
- Positive throughput is favorable; positive CPU, P99 and memory are unfavorable. Being inside the two-parent envelope is not proof of statistical equivalence. All rows remain in the analysis.

## Every case: three-block descriptive change

| Surface | Workload | Throughput | CPU/op | Batch P99 | RSS | PSS |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| native | push | +4.21% | -3.57% | -11.25% | -6.76% | -8.06% |
| native | mixed20 | +1.20% | -2.20% | -9.63% | -4.30% | -5.30% |
| native | mixed50 | +8.43% | -7.18% | -14.39% | -7.80% | -9.64% |
| native | queue8 | +10.74% | -10.31% | -29.28% | -7.74% | -9.50% |
| native | queue8192 | +4.66% | -6.23% | +2.31% | -5.43% | -6.26% |
| native | get | +2.74% | -2.20% | -6.40% | -7.66% | -9.49% |
| native | set | +13.05% | -11.13% | -19.82% | -4.92% | -6.11% |
| native | nx_fail | +22.10% | -17.58% | -33.76% | -6.62% | -8.12% |
| native | hash50 | +10.35% | -9.06% | -16.48% | -7.86% | -9.62% |
| tcp | push | -0.75% | -1.63% | -4.83% | +18.70% | +20.23% |
| tcp | mixed20 | +3.18% | -0.09% | -2.51% | +15.31% | +16.64% |
| tcp | mixed50 | -9.61% | +4.01% | +12.78% | +15.17% | +16.50% |
| tcp | queue8 | +2.61% | -3.62% | -9.55% | +15.82% | +17.02% |
| tcp | queue8192 | -4.46% | +7.69% | -20.11% | +16.26% | +17.39% |
| tcp | get | +2.78% | -1.70% | -1.83% | +16.34% | +17.79% |
| tcp | set | -0.49% | +0.83% | +6.95% | +15.55% | +16.90% |
| tcp | nx_fail | -2.41% | +1.26% | +3.65% | +12.11% | +13.15% |
| tcp | hash50 | +6.57% | -7.68% | -8.91% | +20.59% | +22.34% |
| tcp4 | mixed20 | -1.18% | +2.82% | -7.61% | +10.99% | +11.90% |
| tcp4 | mixed50 | -2.35% | -1.12% | +10.01% | +13.27% | +14.38% |
| tcp4 | get | -5.77% | +5.40% | +9.31% | +17.25% | +18.74% |
| tcp4 | set | +3.04% | -1.30% | +8.69% | +14.54% | +15.76% |
| tcp4 | nx_fail | -1.37% | +1.67% | -1.45% | +11.40% | +12.34% |
| tcp4 | hash50 | -0.05% | -0.22% | -2.59% | +18.88% | +20.45% |

## Memory observations

- native: candidate RSS exceeds both parents in 0/27 blocks and is below both in 26/27. RSS difference against the arithmetic parent midpoint is -476 to -108 KiB (median -292); PSS difference is -476 to -108 KiB (median -292).
- tcp: candidate RSS exceeds both parents in 27/27 blocks and is below both in 0/27. RSS difference against the arithmetic parent midpoint is +1136 to +2374 KiB (median +1728); PSS difference is +1136 to +2374 KiB (median +1728).
- tcp4: candidate RSS exceeds both parents in 18/18 blocks and is below both in 0/18. RSS difference against the arithmetic parent midpoint is +698 to +2360 KiB (median +1588); PSS difference is +698 to +2360 KiB (median +1588).

These process-level increases are a retained negative result even though the earlier type-layout gate showed unchanged TableLock/Shard/ByteStore sizes. They do not identify whether resident code, allocation, initialization or another mechanism is responsible. The present logs are insufficient to assign that cause.

## Every block, including A/A

Columns C/GM are candidate changes against the geometric parent midpoint. A/A is P1/P0 minus one, with its direction retained. See the CSV/JSON for all absolute P0/C/P1 values, both individual-parent ratios, all six metrics and original execution positions.

### native

| Workload | Block | Throughput C/GM | CPU C/GM | P99 C/GM | Throughput A/A | CPU A/A | P99 A/A |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| push | 0 | +0.91% | -0.72% | -4.39% | +5.49% | -4.91% | -46.30% |
| push | 1 | +13.02% | -11.62% | -10.37% | -9.60% | +10.61% | -45.90% |
| push | 2 | -0.76% | +2.20% | -18.43% | +3.53% | -0.93% | +7.51% |
| mixed20 | 0 | -3.91% | +0.42% | +4.90% | -3.59% | +3.73% | +5.72% |
| mixed20 | 1 | +5.93% | -5.14% | -15.37% | +10.24% | -8.29% | -28.18% |
| mixed20 | 2 | +1.83% | -1.81% | -16.88% | -6.14% | +6.61% | +0.11% |
| mixed50 | 0 | +11.76% | -10.17% | -29.46% | +2.18% | -1.18% | +0.00% |
| mixed50 | 1 | +7.27% | -5.34% | -9.20% | -8.71% | +6.23% | +40.06% |
| mixed50 | 2 | +6.34% | -5.95% | -2.05% | +5.66% | -5.37% | -9.08% |
| queue8 | 0 | +13.58% | -11.92% | -7.39% | -11.12% | +12.43% | +39.30% |
| queue8 | 1 | +6.87% | -8.79% | -37.28% | -2.70% | +2.78% | +117.88% |
| queue8 | 2 | +11.86% | -10.21% | -39.10% | +3.25% | -2.77% | +42.65% |
| queue8192 | 0 | +12.36% | -11.01% | -42.77% | +2.72% | -2.64% | -22.04% |
| queue8192 | 1 | -5.65% | +0.07% | +90.54% | -6.88% | +7.52% | -5.87% |
| queue8192 | 2 | +8.13% | -7.42% | -1.80% | +1.71% | -1.88% | -7.61% |
| get | 0 | +3.83% | -3.61% | -13.55% | +3.29% | -2.65% | +4.91% |
| get | 1 | -2.18% | +3.30% | +9.75% | +3.55% | -2.41% | -11.46% |
| get | 2 | +6.79% | -6.05% | -13.56% | -1.29% | +0.81% | +0.00% |
| set | 0 | +16.96% | -14.49% | -35.01% | +0.10% | -0.09% | +1.19% |
| set | 1 | +9.68% | -8.55% | -2.58% | -0.35% | -0.26% | -0.73% |
| set | 2 | +12.62% | -10.25% | -18.59% | +4.45% | -6.30% | -27.33% |
| nx_fail | 0 | +24.72% | -19.78% | -25.43% | +6.88% | -6.72% | +2.26% |
| nx_fail | 1 | +19.78% | -15.19% | -30.72% | -12.20% | +10.04% | +47.54% |
| nx_fail | 2 | +21.84% | -17.71% | -43.74% | +0.66% | +0.40% | +1.09% |
| hash50 | 0 | +16.79% | -13.53% | -26.74% | +6.79% | -4.26% | -22.76% |
| hash50 | 1 | +1.69% | -1.75% | +14.24% | -2.91% | +3.00% | -1.03% |
| hash50 | 2 | +13.13% | -11.49% | -30.39% | +4.94% | -4.35% | -19.40% |

### tcp

| Workload | Block | Throughput C/GM | CPU C/GM | P99 C/GM | Throughput A/A | CPU A/A | P99 A/A |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| push | 0 | -3.09% | -1.90% | +4.78% | -7.09% | +1.05% | -4.50% |
| push | 1 | -2.49% | +2.28% | +4.05% | +24.23% | -2.38% | -28.84% |
| push | 2 | +3.47% | -5.14% | -20.93% | -2.35% | +4.99% | -7.74% |
| mixed20 | 0 | +1.65% | +1.22% | +5.05% | -11.24% | +5.76% | +1.18% |
| mixed20 | 1 | -7.85% | +12.92% | +17.22% | -19.15% | +28.64% | +24.66% |
| mixed20 | 2 | +17.28% | -12.75% | -24.75% | -9.16% | +4.52% | +28.60% |
| mixed50 | 0 | -3.92% | -1.30% | +2.59% | +12.61% | -11.08% | +9.37% |
| mixed50 | 1 | +1.28% | -4.17% | +0.21% | +27.43% | -14.47% | -21.66% |
| mixed50 | 2 | -24.11% | +18.97% | +39.55% | +6.85% | -8.95% | -21.50% |
| queue8 | 0 | +8.79% | -7.89% | -18.97% | +11.59% | -10.48% | -15.56% |
| queue8 | 1 | -5.86% | +7.74% | -10.62% | -2.59% | +2.01% | -15.52% |
| queue8 | 2 | +5.49% | -9.80% | +2.18% | +9.99% | -8.06% | -24.10% |
| queue8192 | 0 | -1.35% | +6.98% | -30.30% | +11.68% | -8.93% | -40.10% |
| queue8192 | 1 | -5.87% | +7.02% | -18.25% | +7.91% | -4.59% | -0.43% |
| queue8192 | 2 | -6.09% | +9.07% | -10.51% | -3.03% | +1.00% | -7.82% |
| get | 0 | +0.99% | +0.27% | -0.20% | +13.71% | -9.15% | -14.15% |
| get | 1 | -11.94% | +11.13% | -3.31% | +38.29% | -25.20% | -21.34% |
| get | 2 | +22.09% | -14.75% | -1.96% | +0.07% | -0.81% | -8.44% |
| set | 0 | -15.98% | +13.16% | +17.75% | +3.47% | -4.13% | -20.66% |
| set | 1 | +22.25% | -14.32% | -12.52% | +0.16% | +0.95% | -1.92% |
| set | 2 | -4.06% | +5.72% | +18.75% | +37.55% | -15.81% | -22.97% |
| nx_fail | 0 | -5.37% | +6.46% | +5.13% | +3.08% | -2.08% | -3.99% |
| nx_fail | 1 | -24.28% | +19.01% | +31.16% | -6.86% | +5.63% | +30.27% |
| nx_fail | 2 | +29.68% | -18.04% | -19.25% | -7.21% | +8.06% | +15.73% |
| hash50 | 0 | +1.58% | -3.90% | -7.11% | -6.28% | +2.38% | -7.19% |
| hash50 | 1 | +5.35% | -3.49% | -13.47% | -8.89% | +4.46% | +17.69% |
| hash50 | 2 | +13.09% | -15.15% | -5.98% | -14.84% | +17.90% | -6.74% |

### tcp4

| Workload | Block | Throughput C/GM | CPU C/GM | P99 C/GM | Throughput A/A | CPU A/A | P99 A/A |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| mixed20 | 0 | -6.84% | +16.65% | -12.95% | -2.96% | +7.76% | -4.98% |
| mixed20 | 1 | -5.43% | +2.99% | +2.57% | +6.50% | -0.94% | -5.22% |
| mixed20 | 2 | +9.52% | -9.51% | -11.66% | +1.65% | +3.17% | -10.46% |
| mixed50 | 0 | -2.25% | -0.63% | +9.09% | -3.09% | +1.87% | +1.85% |
| mixed50 | 1 | -8.59% | +6.33% | +17.67% | -7.89% | +13.57% | -5.26% |
| mixed50 | 2 | +4.22% | -8.50% | +3.73% | +15.14% | -11.72% | -15.37% |
| get | 0 | +2.08% | -0.23% | -0.90% | -8.64% | +10.02% | -1.48% |
| get | 1 | -12.54% | +11.27% | +23.98% | -4.44% | +0.43% | +15.30% |
| get | 2 | -6.28% | +5.47% | +6.30% | -0.87% | +1.57% | +1.86% |
| set | 0 | +2.10% | -3.03% | +8.70% | +8.14% | -2.25% | -1.95% |
| set | 1 | -1.71% | +7.84% | +14.09% | +5.80% | -7.12% | -6.47% |
| set | 2 | +9.03% | -8.05% | +3.54% | +6.56% | -3.66% | -6.32% |
| nx_fail | 0 | -4.00% | +1.95% | +5.94% | -12.97% | +13.54% | +7.67% |
| nx_fail | 1 | -0.38% | +2.24% | -3.65% | +0.58% | -0.48% | -0.14% |
| nx_fail | 2 | +0.31% | +0.83% | -6.23% | +2.14% | -2.38% | -16.75% |
| hash50 | 0 | +1.44% | -2.90% | -7.98% | -4.15% | +8.02% | -16.30% |
| hash50 | 1 | -4.60% | +7.02% | +7.38% | -5.84% | +5.00% | +6.41% |
| hash50 | 2 | +3.19% | -4.40% | -6.46% | -4.80% | +2.62% | +15.04% |

## Largest same-parent spread by surface

| Surface | Metric | Median symmetric A/A factor | Maximum factor | Case / block |
| --- | --- | ---: | ---: | --- |
| native | commands_per_second | 1.0373× | 1.1389× | nx_fail / 1 |
| native | cpu_ns | 1.0373× | 1.1243× | queue8 / 0 |
| native | p99_us | 1.0998× | 2.1788× | queue8 / 1 |
| tcp | commands_per_second | 1.0976× | 1.3829× | get / 1 |
| tcp | cpu_ns | 1.0563× | 1.3369× | get / 1 |
| tcp | p99_us | 1.1769× | 1.6694× | queue8192 / 0 |
| tcp4 | commands_per_second | 1.0542× | 1.1514× | mixed50 / 2 |
| tcp4 | cpu_ns | 1.0349× | 1.1357× | mixed50 / 1 |
| tcp4 | p99_us | 1.0658× | 1.2013× | nx_fail / 2 |

The symmetric factor is max(P1/P0, P0/P1), so both directions of drift contribute. No p-values are inferred from pooled latency samples, and no rows are removed for looking noisy.

## Status

**Measurement replay passes; performance acceptance remains false.** Native gains coexist with repeated TCP CPU/P99 and process-memory costs. Durable modes, active Search/watch/signal/access and complete latest-head behavior remain unmeasured by this panel. This report neither substitutes an old main/e08 ratio nor treats functional gates as performance completion.
