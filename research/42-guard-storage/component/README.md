# Same-process guard storage control

The two binaries exercise the same two-key update with two value representations. A and C are separately compiled definitions of the complete af3f425 Store. B uses the complete candidate Store in this branch. Each binary contains all three implementations. A, B and C coexist in each process, use one cloned RandomState and start with equal shard IDs, table capacities and bucket indices verified for all 16,384 keys. Actual addresses can differ. Compiler folding of A/C is permitted.

The inline64 control inherits the previous fixed driver unchanged. Its callback constructs two 64-byte values from the incremented and decremented counters and the corresponding key IDs. The scalar specialization preserves the same wrapping counter operations, per-caller checksum, request plans and full-state oracle, storing each counter as an i64. A comparison across these binaries changes both the payload representation and the computations required to form it.

Each phase uses a precomputed sequence of adjacent even/odd key pairs sampled from a partition private to the worker. Different workers can still contend on physical shards. Each worker has explicit single-vCPU affinity, checked at startup. An untimed setup resets the active store before every warmup and measured phase. Whole-process CPU and wall time cover release of the start barrier through worker completion. No per-operation clocks, histograms or simulated work are added. After each phase the driver checks every key and every worker's returned-value checksum against an independent serial oracle.

Five independent process blocks per payload/caller count alternate ABBA and BAAB for both the changed implementation and duplicate baseline. Each slot has 4,096 warmup operations per worker and 1,048,576 measured transactions per process. In each block, throughput ratio is the geometric mean of two test throughputs divided by the geometric mean of two A throughputs. CPU/op ratio uses the analogous CPU measurements. The A/C control measures an unchanged-source comparison with different storage and possible code placement. Its ratios are reported directly without adjusting B/A.

## Reproduction

Use Linux x86_64, Rust 1.100.0, the Cargo.lock dependencies from the archived harness, and separate checkouts of the three source identities. Set ARCHIVE to the checkout at 72ad24732422f5c180f4133f5d61220ea9541e38, BASE to af3f425c13d345e168eddb91dec60ee53baee237, and CANDIDATE to this research checkout. Use fresh working and result directories. The preparation step checks all three original harness inputs and both engine sources by SHA-256.

```bash
python3 prepare.py --archive "$ARCHIVE" --base "$BASE" --candidate "$CANDIDATE" --work "$WORK"
python3 run.py --work "$WORK" --out "$OUT" --cpus 0,1,2,3
```

The runner writes the finite order before obtaining the timing lock. All 20 fresh processes run sequentially while it holds the shared benchmark lock. The outputs retain the source and ELF identities, fixed plan, process-scoped route/bucket fingerprints, whole-child context switches and page faults, phase CPU/wall nanoseconds, API counts, per-worker checksums and paired ratios. Process counters include setup, verification and teardown. They cannot apportion a particular transaction's latency. The full API panel supplies the independent application-memory, tail and official deployment comparisons.

## Observed results

All 160 measured phases passed (167,772,160 transactions, plus 160 warmups). The minimum measured process CPU window was 111.09 ms. Each cell is the median [minimum, maximum] of five process-block ratios with the count of ratios favorable to B or C.

| Native value | Callers | B/A throughput | B/A CPU/op | C/A throughput | C/A CPU/op |
|---|---:|---|---|---|---|
| i64 | 1 | 1.040 [0.832, 1.081], 3/5 | 0.961 [0.943, 1.159], 3/5 | 0.943 [0.761, 0.981], 0/5 | 1.061 [1.019, 1.275], 0/5 |
| i64 | 4 | 0.920 [0.838, 1.390], 2/5 | 1.027 [0.814, 1.110], 2/5 | 1.034 [0.809, 1.165], 3/5 | 1.019 [0.891, 1.135], 2/5 |
| 64-byte array | 1 | 1.136 [0.991, 1.631], 4/5 | 0.881 [0.646, 0.970], 5/5 | 1.042 [0.701, 1.124], 3/5 | 0.959 [0.889, 1.367], 3/5 |
| 64-byte array | 4 | 0.952 [0.761, 1.094], 2/5 | 0.989 [0.932, 1.261], 3/5 | 0.997 [0.920, 1.560], 2/5 | 1.008 [0.715, 1.027], 2/5 |

Inline storage reduced CPU/op in all five single-caller inline64 blocks. Four-caller throughput moved in both directions with both payloads. Even identical-source A/C had substantial spread, including a one-sided i64 single-caller shift. Separate binaries, code addresses, table addresses, payload footprints, OS scheduling and public-driver accounting preclude attributing the whole component/public difference to any one mechanism. The aggregated process counters were collected across measured and unmeasured code.

The independent capability probe is reproducible with `python3 probe-pmu.py`. In this environment hardware cycle, instruction and cache-miss events failed with ENOENT. Software context-switch and migration events opened. See `results/pmu.json` for the syscall settings and receipt. There are no per-phase hardware counts.
