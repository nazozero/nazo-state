# Full-path synchronous persistence benchmark

Rust 1.100.0, Edition 2024. This independent crate links the selected Nazo-State
checkout and official Kevy Embedded **7.0.0** with the same `core,persist` feature
selection and dependency versions as the frozen acceptance harness. It does not
change the in-memory engine or provide a RESP comparison.

## Workloads and oracle

* `changing_write`: every call changes a key owned by that worker. A full 64 B
  or 4 KiB payload alternates between two key-specific templates, with the exact
  monotonically increasing version stored in its header. There are no no-op
  same-value writes. Every successful write increments the local expected count.
* `mixed50`: half reads and half changing writes. Writes retain disjoint worker
  ownership; reads can address any key. Role selection is deterministic and
  phase-offset across workers; the exact returned role counts are retained.
* `mixed_tx`: Nazo baseline/candidate only. Each four-call cycle contains two
  reads, one single-key atomic increment, and one two-key transaction that
  increments both versions. Writes and transactions use a shared key pool;
  each transaction chooses distinct keys. Independent local increment ledgers
  are summed to form the exact final per-key oracle. Kevy's transaction path is
  not presented as equivalent to Nazo's durable cross-shard contract.

Whole-run 50/25/25 proportions are exact when operations per thread is divisible
by four. Other positive counts retain their actual role populations; the tool
does not round, drop, or invent calls to force the nominal fractions.

Keys, templates and request choices are determined by the recorded seed. Default
RandomState remains enabled. Its per-process seed and physical shard collisions
are not forced identical. The public API does not expose shard IDs, so the
benchmark does not claim every two-key transaction is necessarily cross-shard.
Explicit cross-shard atomicity belongs to the separate correctness tests.

Both engines receive the same per-worker reusable borrowed request buffer.
Template filling and version stamping are charged to the caller. Nazo's required
ownership clone is charged inside its adapter; Kevy uses its shortest public
borrowed `set` method and retains its native internal copying. Removed Nazo
values are dropped inside the measured call. No destructor work is deferred
past the measurement merely to improve the result.

Preload and its full-payload check are outside the measurement. During reads,
the callback checks identity, length, version and final byte. After all workers
finish, every live key's entire payload and exact version are checked, the
engine is dropped, and a clean reopen must reproduce every full value and
version. The global mutation ledger must equal writes + 2 × transactions.
Successful runs remove only their newly created data directory. Failed runs
retain their directory and receipts. Clean reopen is not a SIGKILL or power-loss
test; those guarantees have separate tests.

## Measurement boundaries

`throughput` and `latency` are independent processes. Throughput has no
per-request clocks or histograms. Latency records separate request and public
adapter/API histograms for read, write and transaction roles, with 3 significant
digits and raw HDR bucket counts. P99.9 is published only when that role in that
process has at least **100,000** samples; missing P99.9 stays null.

* **Request latency** starts before key selection and request-buffer generation
  and ends after the public adapter returns and drops required values. It excludes
  histogram and expected-ledger bookkeeping.
* **API latency** includes the adapter's ownership conversion, engine call,
  callback and Drop; it excludes the shared direct-write request generation.
* **Throughput** is total fixed work / last worker completion from the common
  start. It is not a constant-concurrency steady-state estimate. Each worker's
  start/end, roles and CPU are retained, along with first completion and the
  trailing interval in which active concurrency decreases.
* **Process CPU** spans barrier release through worker joins and the final memory
  sample. It includes caller generation, oracle-header checks, histogram work,
  and the parent resource sampler. Sum worker CPU is reported separately.
  `cpu_window_wall_ns` and `worker_service_wall_ns` retain the distinct windows.
* **RSS/PSS** peak uses only samples after go and before CPU end. The pre-go
  baseline is a separate field and is excluded from peak. Actual sample begin/end
  times and maximum observed interval are preserved; the requested 20 ms interval
  does not imply the scheduler provided an exact 20 ms cadence.

Metrics from different passes, CPU scopes, roles or windows must not be merged.
The benchmark measures the selected deployment's visible CPU and filesystem;
it cannot prove physical exclusivity, hidden quota ancestry or controller-cache
power-loss behavior.

## Build and run

`build.py` copies the identical three-file Rust harness to the specified checkout,
builds under the project lock, and records all production/harness input hashes,
compiler version, build flags, actual command and executable hash. It rejects
source changes during compilation. The target directory must belong to that
checkout; using separate target directories prevents one candidate from replacing
another candidate's executable.

```sh
python build.py --source /absolute/path/nazo-state-baseline --target /absolute/path/nazo-state-baseline/target/persistence-sync-bench
python build.py --source /absolute/path/nazo-state --target /absolute/path/nazo-state/target/persistence-sync-bench
python run.py --baseline-build /absolute/path/nazo-state-baseline/target/persistence-sync-bench --candidate-build /absolute/path/nazo-state/target/persistence-sync-bench --out /durable/filesystem/new-matrix --repetitions 3 --operations 4096
```

The runner chooses the necessary CPUs from current visible affinity by default;
override with `--cpus` after inspecting the target environment. It preregisters
randomized **blocks** of identical workload/threads/payload/pass/repetition.
Within each block, baseline/candidate/Kevy run consecutively, with order rotated
by repetition. The entire block holds `/tmp/nazo-state-round5-timing.lock`.
The WAL data lives under the supplied output directory, which must be on the
intended persistent filesystem rather than tmpfs.

Before running, both builds must match in harness source, compiler and build
flags. Every process rechecks its executable hash while holding the lock.
Timeouts and failures are retained with commands, UTC times and partial output;
the runner stops rather than retrying or overwriting an ID. Paired summaries
retain each repetition and include throughput, process/worker CPU, sampled
RSS/PSS and each role's request/API P95/P99/P99.9.

The default short run is a screening matrix. Its P99.9 is generally unavailable.
Longer runs must set the operation count from the required per-role sample
population, including the 25% transaction role in `mixed_tx`, before execution.

`tail_plan.py` writes a preregistered one-repetition Nazo baseline/candidate plan
with exactly sufficient per-process role populations. Without `--execute` it
only writes/prints the plan. The same command with `--execute` runs it, preserving
adjacent paired blocks and alternating the baseline/candidate order between
groups. The generated plan and each process's qualification are retained.
No role populations are pooled across processes, passes or repetitions.

| Workload | 1 worker: operations/thread | 4 workers: operations/thread |
|---|---:|---:|
| changing_write | 100,000 | 25,000 |
| mixed50 | 200,000 | 50,000 |
| mixed_tx | 400,000 | 100,000 |

These counts qualify P99.9 sample populations. One run per cell remains an
exploratory observation and cannot establish repeatability or confirmation.

```sh
python tail_plan.py --baseline-build /absolute/path/nazo-state-baseline/target/persistence-sync-bench --candidate-build /absolute/path/nazo-state/target/persistence-sync-bench --out /durable/filesystem/new-qualified-tail
```
# Tail-only v2: keep callers active until a common stop

The default remains `--stop-mode fixed`. The exact source and controller used
for the completed 192-process fixed-work v1 matrix are preserved in
[`../evidence/harness-fixed-v1`](../evidence/harness-fixed-v1/manifest.json), with
the hashes from both original build receipts. The old binaries in
`target/persistence-sync-bench` are not overwritten by the v2 builds, which use
`target/persistence-tail-v2`.

Use `--stop-mode keep-callers --pass latency` for v2 tail measurement. Here
`--operations N` is a **minimum for each worker**, not the total amount of work
that worker will perform. A worker registers its threshold exactly once, after
its Nth successful request, histogram record and mutation-ledger update. It then
continues real requests until every worker has registered. The last worker
publishes a common stop timestamp with release ordering; the others observe it
with acquire ordering. Requests already in flight complete and remain fully
counted. This keeps early workers from leaving a large part of the measured
batch with fewer callers.

Every actual successful request, including those after an individual threshold,
contributes to CPU/op, role counts, both histograms and the live/recovery oracle.
Faster callers contribute more samples. Different engines may therefore perform
different total work and extend the common request-sequence prefix by different
amounts. This population is a closed-loop distribution of requests, not an
equal-weight distribution of callers. It must not be pooled with v1 fixed-work
measurements or labeled as identical total work.

Worker records retain actual operations, threshold timestamp/ordinal, observed
stop timestamp and final completion. The common stop-to-last-completion interval
is `stop.common_stop_drain_ns`; the old first-completion-to-last-completion
fields remain separately available. The last in-flight requests and scheduling
still produce a final drain; the benchmark does not claim instantaneous stopping
or constant physical execution concurrency.

The abort flag is checked by every worker. Setup panics are caught before the
ready/go barriers and still participate in both barriers. Request panics and
API errors publish abort; all worker progress is collected before the process
returns failure. A guard also publishes abort during unexpected worker unwinding.
The synthetic `--fault-kind error|panic|cancel|setup-panic` options exist solely
for small functional negative controls, with `--fault-worker` and `--fault-after`.
They are never passed by the ranking/tail runner. Cancellation is cooperative at
request boundaries and cannot preempt a kernel call that has not returned.

V2 retains every memory sample's RSS, PSS, beginning and end, so the sampled
maximum can be independently reconstructed. `memory_before` remains excluded.
Sampling still cannot detect a peak that exists only between observations.

`tail_smoke.py` covers both sources, all three workloads with one/four callers,
64 B and additional 4 KiB transaction cases, default fixed-mode regressions and
four abort/panic negative controls per source. All processes are serialized by
the project lock and all smoke output is marked ineligible for ranking.
`tail_plan.py` defaults to keep-callers, rounds each worker's threshold to a
multiple of four and records **minimum** role populations. It binds both build
receipts, executable/source hashes and the controller/generator identities.
Preregistration alone executes no benchmark; `--execute` is a separate action.
