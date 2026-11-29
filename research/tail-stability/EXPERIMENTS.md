# Frozen experiment plan

Source: F parent `ac8f72426d1563c524b933df5c50b9980f461033` versus candidate `51b780acc063c5a5d9b55d2b107d75860e7ce448` (identical tree to local compile source `b773d5b`). Exact compiler inputs and ELF hashes are in `results/build.json`. The only production behavior change is checkpoint guard mode. No spinning pacer is used.

## Hypothesis and counter-hypotheses

Exclusive snapshot locks block reads unnecessarily. Upgradable guards may reduce read stalls while preserving all mutation exclusion and checkpoint serialization. They may also let new readers compete with serialization, extend the checkpoint, or remain borrowed after its completion and delay writers. All outcomes count. The read progress tests and two failing negative controls establish a mechanism, not a timing improvement.

## Formal matrix (frozen before timing)

- `checkpoint-plan.json`: 30 runs, three repeats of parent/candidate pairs. Read-only at 50k/s for 6s; mixed20 at 10k/s for 15s; independent 3-reader/1-writer lanes at 8k/s for 15s. 8,192 keys, 256B values, 256 shards, four workers. Read and mixed compare no checkpoint / checkpoint every 100ms; split measures concurrent checkpoint. Pair order alternates. Each run also has 1s of continuous-schedule warmup.
- `comparators-plan.json`: 51 runs. Nazo/Kevy/Redis/Valkey read and mixed20 at 15k/s for 10s, and Nazo/Kevy 99%-hot mixed50 at 30k/s for 6s, each three times. Nine noop calibrations cover 15k/30k/50k/s. 8,192 keys, 64B values, 256 embedded shards. Engine order rotates. Twelve additional Redis/Valkey runs compare one I/O thread against four under the same load, to avoid treating an unfavorable thread configuration as the best competitor. These controls were added before formal timing.
- `durability-plan.json`: 12 runs. Four adapters, three repeats, single-key synchronous-ack mixed20 at 6k/s for 20s, 1,024 keys, 64B payload. Nazo and Kevy use configured synchronous persistence; Redis/Valkey use AOF always. This is not proof of equivalent cross-key crash atomicity or physical power-loss behavior.

All programs use exact planned arrival times, retain late arrivals in their original cohort, and drain every planned request. Aggregate/read/write scheduled-to-completion, queue and service distributions are separate. HDR has three significant digits. P99.9 is qualified only for cohorts with at least 100,000 observations; smaller observed ranks stay explicitly descriptive. Repeats are not pooled to hide instability. Background schedules are end-exclusive; every task whose scheduled start is before the end is joined and charged in all-work drain.

## Resource and correctness accounting

Every owned run is serial, with no concurrent owned build, and acquires the existing `/tmp/nazo-state-round5-timing.lock` across setup, timing and teardown. It waits for at least 256MiB of workspace free space before starting. Six initially uncoordinated complete rows were interrupted/quarantined; see `results/coordination-correction.json`. These rows are excluded for protocol reasons, not selected by performance. Worker CPUs 0–3, background 4; an external server uses 4–7. The process tree shares guest CPU 0–7. These logical affinities do not establish physical exclusivity, eliminate other project activity, or imply equal native-versus-network architectures. Hardware PMU cycles/instructions return ENOENT; software task-clock is available. Actual WAL paths use `/workspace`, reported as `/dev/vdb` ext4, not the tmpfs root filesystem.

Each process checks every read's complete key-specific payload and the final complete table, and reports errors rather than dropping failed samples. Writes replace the same key-specific payload; independent engine semantic/recovery tests cover mutation correctness. This is not a benchmark-based linearizability proof. Setup, final full-table verification and final engine teardown are outside the measured service window; replacement destruction is inside operations. Kevy's asynchronous final teardown is not claimed as equivalent synchronous reclamation.

CPU includes the generator, pacing, histograms and background work. External server CPU is sampled at the same boundaries; it must be non-null. Measurement calling-thread CPU sums foreground and explicitly managed background threads separately from the raw process snapshots. Snapshot calls have before/after clock brackets; no simplistic zero-error CPU attribution is claimed. Main-thread snapshot lateness and residual warmup work are retained. The harness's conservative zero-warmup-overhang CPU qualification often fails even for small sleep overshoot: this does not justify discarding the run. Any CPU conclusion must show the overhang and bound possible accounting bias, not erase it. Server CPU tick resolution is coarser than native getrusage. RSS/PSS includes harness data and histograms; server memory is additional.

Preflight ([smoke.jsonl.gz](results/smoke.jsonl.gz), 8 runs) is retained separately. It observed scheduler tails even for noop and saturation of some 50k/s competitors. It is not formal improvement evidence. Configurations were reduced before this fixed formal matrix; different-rate rows are never used to claim a same-load win.

## Decision rules

After the first five coordinated rows, the controller was stopped while waiting
for the next shared lock (exit 130; no new benchmark was active). Lock acquisition
was changed from 0.5-second nonblocking polling to a blocking kernel wait. The
complete-run lock scope, binaries, plans, CLI, timing and CPU definitions are
unchanged. All five rows remain in place and exact-plan resume skips them; no
measurement is replayed. Both orchestration hashes and the retained-prefix hash
are recorded in `results/lock-acquisition-correction.json`.

A causal read-progress repair can be semantically accepted without a general speedup. A performance promotion requires matched offered rate, exact payload correctness, no hidden drain or throughput loss, and CPU/read/write/checkpoint results considered together. A practical comparison is inconclusive when run ranges overlap widely, no-op scheduling dominates, or CPU accounting error can explain the difference. No compiled input or workload changes during the matrix; the orchestration-only correction above is separately identified. All adverse runs, failures and timeouts are retained; no automatic retries. The formal dedicated-host gate #35 remains open. No automatic main merge.
