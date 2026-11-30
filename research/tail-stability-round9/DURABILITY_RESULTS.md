# U9 persistence cohort: independent review

## Result

The new U9 persistence cohort is complete: **12/12 planned rows, 1,440,000/1,440,000 measured calls, zero operation, warmup or final-payload errors**. All rows used the F8 **parent** ELF; the checkpoint candidate was not exercised. This completes a new cohort and does not splice new rows into the historical U8 five results or reclassify its seven missing receipts.

The frozen plan, commands, run order, source inputs, binaries, effective server settings, counts, histogram qualification, CPU arithmetic, sample brackets, drain and throughput arithmetic were independently checked. 284 assertions passed. The JSON retains every row, including the one whose measurement-window CPU accounting is unqualified. Quantiles come from the persisted HDR summaries; raw per-request samples are not available for an independent quantile rebuild.

Sources: [frozen plan](results/durability-plan.json), [12 losslessly compressed raw receipts](results/durability.jsonl.gz), [build receipt](results/build/receipt.json), [environment](results/environment.json), and [independent calculations](results/durability-independent-review.json).

## Fixed identity and contract

| Component | Frozen identity |
|---|---|
| Engine and adapter inputs | F8 `cb6b816923bd6f074599e7eda7afed3dea2df7d5` |
| U9 benchmark and runner | `b5d51f72e94a8eac814edb564441b734d215f22f` |
| Parent ELF SHA-256 | `84da695368d0fc3d4ace097d1eb0bebb10c0f11850ac7c071326e996ff49aa1c` |
| Runner SHA-256 | `90f5df48f611b2edabc5738079a62c04bccda33717dbbfb0653d2fe618da11c9` |
| Plan SHA-256 | `cc4f47ec70a23bd6f541e745f3b3b27dd785a7cc2f24e96f4b24d14bfdde8cd7` |
| Raw cohort SHA-256 | `c4e05c23d670d534711926a68efc3be475e50d8de6d757444cf1a61a98914070` |
| redis server SHA-256 | `00f7beaffbb7dab09f3d709b16ba3d46d004b53b082874ca66e0f67e7d6014bd` |
| valkey server SHA-256 | `8cc017f08079d4561883d5e6bf5302f85e22ec420c9456dd659776a881db4937` |

All 12 build-input hashes match the frozen Git files: nine engine/adapter inputs match F8 and three U9 benchmark inputs match the runner commit. Both before/after ELF hashes match each receipt; current parent and server ELFs also matched at review. Rust 1.100.0, release, thin LTO, one codegen unit and debug level 1 were fixed by the build receipt. The locked Kevy dependency identities are retained in the JSON.

Each run schedules 6,000 calls/s for 20 s after 1 s of continuous warmup: 1,024 keys, 64-byte key-specific values, 256 shards, four workers on CPUs 0–3, spin=0, fixed seed, 96,021 measured reads and 23,979 measured replacements. No checkpoint, transaction, maintenance or trace task executes. Each aggregate contains 120,000 observations, so aggregate P99.9 is exposed; read-only, write-only, per-worker and 1 s window P99.9 remain descriptive because each has fewer than 100,000 observations.

Nazo opens DurableStore; Kevy configures AppendFsync::Always. Redis 8.12.0 and Valkey 9.2.1 run on CPUs 4–7 with io-threads=4, appendonly=yes, appendfsync=always, no-appendfsync-on-rewrite=no, automatic AOF rewrite disabled, save empty, maxmemory=0 and all six recorded lazy-free switches disabled. Every external row passed CONFIG GET verification. These are successful single-key sync contracts. The deployment paths differ: RESP includes transport and a separate server; embedded calls do not. The comparison does not prove equivalent physical power-loss behavior.

## Per-run latency

All figures below are milliseconds. P95/P99/P99.9 are scheduled-arrival to completion; queue P99 is arrival to API start; service P99 is API start to completion.

| Run ID | P95 | P99 | P99.9 | Queue P99 | Service P99 |
|---|---:|---:|---:|---:|---:|
| u9-sync-nazo-durable-r0 | 1.053695 | 7.208959 | 29.540351 | 6.565887 | 1.227775 |
| u9-sync-kevy-durable-r0 | 0.755199 | 2.058239 | 7.155711 | 1.472511 | 0.931327 |
| u9-sync-redis-r0 | 1.140735 | 6.619135 | 21.250047 | 5.967871 | 0.966143 |
| u9-sync-valkey-r0 | 3.649535 | 23.248895 | 72.810495 | 22.609919 | 1.431551 |
| u9-sync-kevy-durable-r1 | 0.797183 | 2.127871 | 7.929855 | 1.567743 | 0.937983 |
| u9-sync-redis-r1 | 3.477503 | 32.145407 | 64.585727 | 31.473663 | 1.264639 |
| u9-sync-valkey-r1 | 31.227903 | 73.596927 | 95.944703 | 72.941567 | 1.784831 |
| u9-sync-nazo-durable-r1 | 0.951295 | 3.643391 | 16.195583 | 3.043327 | 1.165311 |
| u9-sync-redis-r2 | 2.961407 | 78.839807 | 112.263167 | 78.249983 | 1.046527 |
| u9-sync-valkey-r2 | 6.578175 | 66.420735 | 140.115967 | 65.765375 | 1.504255 |
| u9-sync-nazo-durable-r2 | 5.812223 | 41.222143 | 103.284735 | 40.632319 | 2.160639 |
| u9-sync-kevy-durable-r2 | 3.184639 | 15.130623 | 30.851071 | 14.491647 | 1.734655 |

Large end-to-end tails are accompanied by large arrival-to-start queues, including Nazo r2 at 41.222143 ms end-to-end P99 versus 40.632319 ms queue P99 and 2.160639 ms service P99. These marginal quantiles do **not** establish a percentage contribution or identify the initial blocker: one slow API call can hold up later calls on the same worker. Do not subtract percentiles. These rows do not isolate scheduler, filesystem, journal or shard-lock causes. Checkpoint and transaction code is not executed here.

Redis r2 has 84.738935 ms warmup backlog, but its tail is not confined to that boundary: the scheduled [2 s, 3 s) window has 122.093567 ms P99. Its latency observations remain in the cohort.

## CPU, completion and accounting limits

CPU below is microseconds per completed call. Process CPU is user+system CPU of the harness/native engine or RESP client. Total adds external server CPU for RESP. Cohort CPU sums calling-thread intervals from each thread’s first measured job to its end; for RESP it is **client only** and excludes server CPU. Pacing and instrumentation are charged.

| Run ID | Process CPU | Server CPU | Total CPU | Cohort CPU | Window CPU qualified |
|---|---:|---:|---:|---:|---|
| u9-sync-nazo-durable-r0 | 26.762 | — | 26.762 | 26.738 | yes |
| u9-sync-kevy-durable-r0 | 25.700 | — | 25.700 | 25.661 | yes |
| u9-sync-redis-r0 | 32.075 | 44.500 | 76.575 | 32.043 | yes |
| u9-sync-valkey-r0 | 26.203 | 192.000 | 218.203 | 26.185 | yes |
| u9-sync-kevy-durable-r1 | 26.643 | — | 26.643 | 26.624 | yes |
| u9-sync-redis-r1 | 31.782 | 45.500 | 77.282 | 31.759 | yes |
| u9-sync-valkey-r1 | 26.026 | 195.333 | 221.359 | 26.006 | yes |
| u9-sync-nazo-durable-r1 | 24.732 | — | 24.732 | 24.688 | yes |
| u9-sync-redis-r2 | 30.773 | 46.083 | 76.856 | 30.577 | **no** |
| u9-sync-valkey-r2 | 28.723 | 194.750 | 223.473 | 28.704 | yes |
| u9-sync-nazo-durable-r2 | 34.968 | — | 34.968 | 34.927 | yes |
| u9-sync-kevy-durable-r2 | 26.831 | — | 26.831 | 26.811 | yes |

The predeclared CPU rule is warmup backlog=0 and process snapshot at most 1 ms late. It qualifies **11/12** rows. Redis r2 fails because warmup backlog is 84.738935 ms; its process snapshot is only 0.147460 ms late. Its server-before sampling bracket also lasts 1.172788 ms. All raw CPU values are retained, but that row cannot support a qualified measurement-window total-CPU comparison. Cohort client CPU excludes warmup calling intervals, yet cannot repair server-window attribution. Server CPU uses /proc ticks and separate start/end brackets; the qualification flag is a boundary check, not proof of unbiased or exact per-request CPU.

All 120,000 calls drain in every run. Eleven runs finish every request within the nominal 20 s deadline. Valkey r1 finishes 119,982 by the deadline and drains the remaining 18 in 4.299204 ms; its all-work drain is 4.637544 ms. Its completed rate including request drain is 5,998.710516/s, including all-work drain 5,998.609059/s. The other runs have zero request drain and 6,000/s completed including request drain. No calls are dropped to improve tails. This offered-rate experiment does not measure maximum throughput.

## Memory and environment

The JSON contains each before/after native-or-client and external-server RSS/PSS snapshot. The table gives ranges across the three repeats, in KiB. RSS totals may double-count shared pages; PSS sums allocate sampled shared resident pages. Neither is engine-only memory: the generator, payloads and HDR histograms are included.

| Engine | After native/client RSS | After server RSS | After native/client + server PSS |
|---|---:|---:|---:|
| nazo-durable | 130960–131020 | — | 130256–130315 |
| kevy-durable | 131712–131728 | — | 131012–131029 |
| redis | 130768–130772 | 8612–8736 | 137692–137799 |
| valkey | 130768–130772 | 8316–8540 | 137398–137606 |

The VmHWM-derived lifetime_rss_peak_kib field is **not qualified as a true peak**: Redis server values decrease in all three runs (8652→8628, 8764→8736, 8648→8612 KiB), despite the same recorded server process. The frozen parser reads VmHWM directly; the evidence does not identify why this environment reports it non-monotonically. Preserve the raw values and avoid lifetime-peak claims. Endpoint RSS/PSS do not establish transient peak memory.

All rows record the same cooperative lock held across full setup, measurement and teardown. Time waiting to acquire that lock precedes each run and is distinct from per-request queue latency. The environment records CPUs 0–8, Linux 6.18.57 and /workspace on /dev/vdb ext4; physical exclusivity and hardware PMU availability are unproven, and cgroup quota/stat files are unavailable. The lock excludes participating jobs only. No particular other workload or host component is causally identified by this cohort.

## Scope of the conclusion

This cohort closes the new 12-run persistence evidence gap with explicit identities, honest accounting and all observations retained. It does not validate a candidate speedup, a CPU/throughput regression gate or an engine ranking. Three repeats and the observed tail variability cannot separate environmental interference from intrinsic engine cost.

Read and final validation compare complete key-specific bytes, but all writes replace a key with the same payload. These timing runs have no new versioned recovery oracle, no crash/reopen step and no linearizability proof. The separate public I/O-gate experiment provides versioned process-crash evidence; it must keep its own identity and cannot be counted as a physical power-loss test or as part of these timings.
