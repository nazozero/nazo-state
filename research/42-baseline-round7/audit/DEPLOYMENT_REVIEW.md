# Deployment diagnostic: independent numeric and contract review

Scope note: this audit predates the separately identified P Drop adoption.
Its current-file comparisons describe the source preserved in `57f07a0`.
Later source and targeted validation are in `../POST_MEASUREMENT.md`; none of
these 108 observations is attributed to that later source.

**The retained 108-run campaign is internally consistent. It does not establish
full semantic equivalence, a regression-free default, or a universal Nazo win.**
The four-worker read and mixed workloads retain adverse Nazo results against
Kevy, including higher CPU per completed operation. Single-worker synchronous
writes also have a lower Nazo throughput median than Kevy. These observations
remain in the result; no run was removed, replaced or rerun by this reviewer.

This is internal cross-review. The reviewer authored the transaction-index
optimization, but did not author the benchmark or deployment script. This audit
read source and retained data, independently reconstructed the matrix and
arithmetic without importing `deployment.py`, and ran no engine, benchmark or
compiler. Machine-readable counts, hashes and adverse comparisons are in
`DEPLOYMENT_CHECKS.json`.

## Provenance

The launch commit is `2a89e185e5b1f630621e81775e3ee1d3c162e8b6`. The script's
declared measured-source commit is
`b1a529b0fc13b23823af0c8e9f7706a549172fe3`; the build receipt records Git HEAD
`0c3f24eae79a6b86b495834d4e7562ad46414f57`. These labels differ, but **all 20
measured source files are byte-identical at all three commits, in the current
files, and in both build-receipt source maps**. The script itself matches the
launch commit and manifest hash. The receipt's locked, offline release build
records Rust 1.100.0, and both crate manifests use Edition 2024. The recorded
build was an up-to-date Cargo build, not a claimed independent clean rebuild.

The raw report reads Git HEAD and worktree status at runtime in
`benchmarks/src/main.rs`. All 108 reports record the launch commit and
`source_dirty=true`; this broad worktree status is retained and is not silently
rewritten to a clean status. The measured-source hash checks establish the
narrower fact needed here: the code bytes used by this campaign agree with the
frozen source map.

| Bound artifact | SHA-256 |
|---|---|
| Main benchmark ELF | `acf2ba8894bc53540e1cdd1532e067149dcd5a22be918af656e8cfbfc8260795` |
| Deployment script | `c08331d579446281442fd3f7518de78160054e018a447bedde39111fe27d62e6` |
| Decompressed `runs.jsonl.gz` | `465a538701efdbfbc38a9855c57cf0c6494df7a6e6d61f10ada3d3fd05551414` |
| `summary.csv` | `c05d34aa207bc2f6081cea33cdc25d1f333cbe93afb82dd661e91fdd06bb329d` |

The actual harness ELF, Valkey 9.2.1 ELF, Redis 8.12.0 ELF, build receipt and
build log all match their recorded hashes. The exact server hashes are in the
checks JSON and original manifest. Redis deliberately uses the inherited
`--engine valkey` RESP adapter with the Redis binary; the wrapper's `reference`
and recorded server version identify the product. Its rows must not be merged
into the Valkey product group.

## Completeness and recomputation

Evidence is `../results/deployment/{manifest,receipt}.json`, `runs.jsonl.gz`,
`summary.csv`, plus `DEPLOYMENT_BUILD.json` and `DEPLOYMENT_BUILD.log`.

- The independently reconstructed deterministic shuffle matches all **108**
  tasks, ordinals and actual argv: **36 configurations**, repetitions 0, 1 and
  2 for each; 72 memory, 24 synchronous-ack and 12 pipeline processes. Each
  process has its own directory. All requested modes, threads, keys, payload,
  shards, seeds, durations, warmups, sampling and server paths agree with the
  child reports. The inner child repetition is correctly zero because each
  child executes one repetition.
- The rows contain **411,314,226 completed operations** and **398,050,628
  latency observations**. Attempts equal successes in every row; errors and
  rejections are zero, `first_error` is null and `invariant_ok` is true. All
  successful-child stderr is empty. No failure artifact exists. The inspected
  script stops on child/validation failure, retains stdout/stderr and does not
  automatically retry a slow or failed configuration.
- All **1,092 floating-point equations** for throughput, CPU deltas, CPU/core
  aggregation and normalization agree within relative tolerance 1e-12 and
  absolute tolerance 1e-9. All **288 summary rows** have correct coverage and
  repetition counts; their **807 numeric cells** and **57 required null cells**
  independently match the raw minimum, middle value and maximum.
- All 108 sample-count equations and quantile-order checks pass. An additional
  retained-checksum check passes for 30 pure-read rows (`304 * operations`),
  54 pure-write rows (zero) and 24 mixed rows (valid multiple/range of the
  length/endpoints projection). This does not validate payload interiors or a
  final key state.
- All 168 client/server CPU endpoint pairs are monotonic. All 336 per-process
  memory-peak bounds and 216 aggregate memory-peak bounds pass. There are no
  decreasing VmHWM endpoint pairs in this campaign. Periodic memory samples
  and original histograms are not retained, so the audit cannot reconstruct
  their exact sampled maxima or percentile ranks independently of the source.

## What the measurements establish

All byte workloads write the same 64-byte `x` value to every 16-byte key.
Reads reject an unexpected missing value and consume length plus first/last
bytes. The harness does not compare this checksum with an expected result and
does not verify every final payload. For these workloads, its final invariant
is only absence of operation errors; the integer sum fields are null. The
extra projection check above is still much weaker than a full-byte oracle.
Concurrent linearizability, arbitrary native values, owned non-Clone removal,
complete transactions and TTL reclamation are outside this diagnostic. This
campaign has no separate Baseline executable/control, so it cannot establish
candidate-versus-Baseline nonregression.

Both embedded engines receive 256 shards and retain their ordinary public
hashers and API paths. The servers retain their own physical representations.
These non-TTL workloads start no embedded maintenance loop; maintenance 100 ms
maps the servers to 10 Hz. No artificial common hasher or clock policy was
introduced to imply an algorithm-only comparison.

Each measured operation, or complete 32-request pipeline batch, is timed and
recorded in an HDR histogram with three significant digits. Throughput includes
the clocks, histogram updates, random workload generation and worker loop.
This is closed-loop service duration, not a fixed-arrival latency SLO. Setup,
prepopulation, warmup and worker construction precede the measured phase;
engine destruction and directory cleanup follow it. The wall denominator ends
at the last worker's recorded finish, bounded below by the requested duration.
CPU snapshots bracket a slightly broader interval, including harness result
merging and worker joins. CPU/op is therefore the measured client-plus-server
process cost per completion, not isolated engine CPU or PMU cycles.

RSS/PSS include the load generator/client, engine/runtime and direct managed
server PID when present. The totals use the largest paired client/server
snapshot sum, not the sum of two independently timed process maxima. Sampling
is every 100 ms plus endpoints; this is not an exact allocation peak. Threads
inside each PID are included, arbitrary descendant processes are not. The
shared 0-8 CPU affinity is not proof of nine exclusively reserved physical
cores. Single-request server scenarios use one I/O thread; pipeline scenarios
request four. These are deployment costs with different transport paths.

The synchronous-ack policy is established by the frozen adapters:
`DurableStore`, Kevy `AppendFsync::Always`, and server `appendonly yes`,
`appendfsync always`, `no-appendfsync-on-rewrite no`. Successful acknowledgements
under those configured policies are observed. There is no CONFIG GET policy
readback, syscall tracing, I/O-failure injection, crash recovery or power-loss
test, and no proof of equivalent durable transaction histories. The data root
is under `/workspace` on recorded `ext4` source `/dev/vdb`; that mount label
does not establish the underlying physical media or power-loss guarantees.

## P99.9 admission and pipeline units

The threshold is 100,000 **latency observations per process**, not completed
requests pooled across processes. Exactly **53/108** raw rows qualify; **55**
are normalized to null. Exactly **17/36** configuration summaries have three
qualifying repetitions. Eighteen configurations have zero eligible repeats;
one has two. The raw, lower-confidence HDR field remains in the archive for
provenance and must not be substituted for a normalized null.

The exceptional two-of-three group is Valkey memory `mixed50`, four workers:
repeats 0/1/2 have 95,583 / 105,641 / 139,431 observations. The summary correctly
leaves its P99.9 minimum, median and maximum blank; it does not select only the
two faster repetitions. All 24 synchronous-ack processes have 598-4,063
observations. All 12 pipeline processes have 31,035-43,232 observations. Neither
scenario admits a P99.9 summary. Their P95/P99 remain observed small-sample
estimates, not confidence guarantees.

For pipeline rows, `samples * 32 == completed operations` everywhere. Throughput
counts requests, but P95/P99 describe the **whole 32-request batch**. They must
not be divided by 32 or presented as request percentiles. Each three-repeat
percentile summary is a summary of three reported percentiles, not a pooled
histogram percentile.

## Concrete results, including adverse observations

The following are independently recomputed three-repeat medians. Each metric
has its own median; one should not combine them as if they came from a selected
single representative run. Throughput is instrumented as described above and
must not be numerically interchanged with the separate same-ELF campaign's
uninstrumented throughput pass.

### Embedded memory, four workers, 65,536 keys

| Workload | Nazo / Kevy M operations/s | Nazo / Kevy CPU ns/operation | Nazo / Kevy P95 ns | Nazo / Kevy P99 ns | Nazo / Kevy P99.9 ns |
|---|---:|---:|---:|---:|---:|
| Read | 10.059 / 12.547 | 397.141 / 318.397 | 436 / 339 | 560 / 409 | 3,247 / 746 |
| Mixed 50/50 | 6.072 / 7.100 | 630.708 / 513.387 | 755 / 812 | 929 / 1,143 | 23,071 / 18,463 |
| Write | 7.291 / 4.723 | 490.190 / 761.219 | 663 / 1,005 | 806 / 1,295 | 18,767 / 34,143 |

Nazo's read throughput is 19.83% lower and CPU/operation 24.73% higher than
Kevy; its read P99.9 is 4.35 times Kevy's. Mixed throughput is 14.47% lower,
CPU/operation 22.85% higher and P99.9 24.96% higher, despite better P95/P99.
Writes favor Nazo on all displayed medians. One-worker memory read/write/mixed
throughput also favors Nazo, at 3.612 / 3.444 / 3.378 M operations/s versus
Kevy's 3.021 / 2.500 / 2.813. These directions depend on workload and concurrency.

Nazo's four-worker read/mixed/write sampled total RSS medians are
17,368 / 17,588 / 17,528 KiB versus Kevy's 18,268 / 18,464 / 18,596 KiB; PSS
medians are 16,662 / 16,882 / 16,822 versus 17,560 / 17,758 / 17,890 KiB.
Those modest footprint advantages do not erase the read and mixed CPU/tail
disadvantages.

### Configured synchronous acknowledgements, 256 keys

| Engine / workers | Operations/s | CPU ns/operation | Sampled RSS / PSS KiB | P95 ms | P99 ms |
|---|---:|---:|---:|---:|---:|
| Nazo / 1 | 1,475.435 | 47,425.474 | 2,492 / 1,786 | 1.052 | 1.839 |
| Kevy / 1 | 1,526.934 | 52,390.308 | 4,816 / 4,106 | 1.028 | 1.842 |
| Valkey / 1 | 1,406.805 | 92,506.938 | 9,672 / 8,012 | 1.051 | 1.854 |
| Redis / 1 | 1,510.623 | 105,890.139 | 10,332 / 8,676 | 1.001 | 1.516 |
| Nazo / 4 | 3,576.156 | 48,452.221 | 3,336 / 2,630 | 1.889 | 3.387 |
| Kevy / 4 | 3,179.059 | 56,608.417 | 5,372 / 4,662 | 2.107 | 3.496 |
| Valkey / 4 | 2,805.593 | 76,427.997 | 10,472 / 8,812 | 2.134 | 5.489 |
| Redis / 4 | 2,719.688 | 84,187.408 | 11,128 / 9,472 | 2.341 | 4.764 |

Nazo's one-worker throughput is 3.37% below Kevy and its P95 is 2.34% higher;
its P99 also exceeds Redis's. Four-worker medians favor Nazo in this bounded
configuration. All P99.9 entries are intentionally absent. These medians are
not claims of statistical significance or cross-engine crash equivalence.

### Server pipeline, four client workers and four I/O threads

| Server / workload | Requests/s | CPU ns/request | CPU cores | Sampled RSS / PSS KiB | Batch P95 / P99 microseconds |
|---|---:|---:|---:|---:|---:|
| Valkey / read | 619,378.034 | 5,040.465 | 3.160 | 20,484 / 18,828 | 368.127 / 609.791 |
| Valkey / write | 525,769.429 | 4,426.599 | 2.475 | 20,440 / 18,784 | 382.975 / 919.551 |
| Redis / read | 577,873.829 | 3,413.364 | 1.930 | 23,376 / 21,724 | 381.695 / 657.919 |
| Redis / write | 571,387.571 | 3,485.130 | 1.965 | 22,844 / 21,192 | 398.591 / 1,156.095 |

For comparison, the single-request, four-worker server read medians are
61,968.658 Valkey and 66,009.348 Redis requests/s; write medians are
51,568.865 and 54,042.222. Pipeline batching changes the dispatch, transport and
I/O-thread arrangement together. Its improvement cannot be assigned solely
to a storage algorithm, and its batch tails are a different unit.

## Variation and acceptance boundary

The retained ranges are material. Redis single-worker synchronous writes span
597.894-1,571.192 operations/s, a 2.63-times range. Nazo single-worker memory
mixed throughput spans 2.566-4.128 M operations/s; its write throughput spans
2.523-3.867 M operations/s. Nazo four-worker read spans 8.047-10.824 M
operations/s while Kevy spans 12.277-12.754. All three runs remain in each
summary. The data do not determine the cause of these variations, and no
slow run is discounted as an environment artifact.

The deployment campaign adds useful integration observations, especially
instrumented byte paths, configured synchronous acknowledgements and explicit
pipeline costs. It does not repair the same-ELF campaign's existing regressions
or supply its missing general no-regression claim. The candidate remains a
research result with specific sparse-expiry benefits and concrete ordinary-path
costs to resolve; promotion to a universally better default is unsupported.
