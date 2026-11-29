# Independent harness review

Reviewed 2026-11-30, Asia/Shanghai. Static review of
`bench/src/main.rs` and the reused `benchmarks/src/resp.rs`; no performance
campaign was run by this reviewer. Initial reviewed main-source SHA-256:
`545b3b85913100d46bcff92037c43f0ad162eb2a256894bca6275779b96a7d17`.
The author was still completing documentation/tests during this review, so
this is a review of the identified content, not a claim that a later binary
has the same identity.

## Verdict

The harness implements the intended fixed-arrival, fully drained model without
an observed schedule-reset or omitted-request tail bug. It is suitable for
the planned non-expiring memory and checkpoint experiments after freezing its
final source/binary. CPU conclusions require the boundary checks below. The
`ttlread` mode is an all-live TTL-read control, not an equivalent expiry-burst
experiment. No single measurement here establishes physical-host stability or
cross-engine crash equivalence.

## Accepted mechanisms

- **Fixed offered work.** Job IDs partition as `id, id + workers, ...`, and
  intended arrival is `origin + floor(job * 1e9 / rate)`. Neither a late call nor
  a blocking checkpoint changes later job deadlines. Each lane performs every
  scheduled job before returning. This is an implicit FIFO queue per worker,
  rather than a common queue served by whichever worker is free.
- **Correct latency decomposition.** `started - arrival`, `finished - started`,
  and `finished - arrival` use the same operation timestamps. Scheduled warmup
  versus measurement membership does not change when a late operation executes.
  Completion errors remain in latency distributions, and failures are counted
  separately. A low latency from a failed call cannot pass `semantic_checks_pass`.
- **Read/write distributions.** Reads, writes and their combined histograms are
  distinct. HDR reports three significant digits; P99.9 has a descriptive field
  at all counts and a separate 100,000-sample gate. That count gate is a reporting
  convention, not a statistical proof of independent samples or stable tails.
- **Arrival windows.** The window index is derived from the scheduled timestamp,
  retaining late completion in the original window. Last partial-window length
  is correctly expressed in milliseconds. These are arrival cohorts, not counts
  of all completions whose wall-clock timestamps happen to fall in each second.
- **Drain accounting.** Request throughput divides by at least the full offered
  measurement duration and extends through the final foreground completion.
  The separate all-work denominator includes background-thread join. Completion
  before the measurement deadline is counted separately from final success.
- **Background join.** Every scheduled checkpoint/maintenance event is joined
  before the process CPU endpoint. The event schedule also remains fixed if an
  event overruns. Histogram aggregation happens only after all worker joins.
- **Oracle.** Reads compare the full key-specific byte payload, not an invariant
  prefix, pointer, value length or checksum of the requested key. A final complete
  traversal checks all keys. Writes intentionally replace with the same expected
  value, so this oracle is not a proof that every write occurred exactly once or
  a linearizability test; separate engine tests remain necessary.
- **Allocation/lifetime boundary.** Nazo and baseline writes allocate the owned
  bytes they retain and synchronously drop the returned old value within the
  operation. Kevy copies the same input bytes through its public `set` path.
  Whole-store teardown and final oracle validation occur after the timing
  endpoint, and the output identifies this scope.
- **Pacer.** No busy spinning is used at `spin_ns = 0`; nonzero spin is explicit
  and counted in CPU. Noop follows the same schedule and recording path, making
  wakeup/instrumentation limitations visible. Noop does not simulate engine
  allocation or server work and should never be subtracted from percentiles.
- **RESP.** Each worker has a preopened persistent TCP connection. The reused
  parser validates bulk payload bytes; no retry or reconnect changes the offered
  schedule. Both read and write timeouts are 30 seconds. Native and TCP results
  need separate deployment labels.

## Required interpretation checks

### CPU start-boundary lateness

The main thread sleeps until the measurement boundary, then records process
CPU. If it wakes late, early measurement CPU is omitted. The output exposes
`cpu_snapshot_late_ns`. Compare it with the run duration and reject a CPU
non-regression inference when this omission is material. An unchanged offered
rate does not repair missing CPU. Worker counters provide a useful independent
diagnostic; they are not a replacement for background/server CPU.

The final endpoint occurs after background joins and before histogram merging,
which correctly keeps that expensive report generation out of timed CPU. Memory
sampling and control-thread bookkeeping between the endpoints remain included.

### Warmup backlog

Membership uses intended arrival, while process CPU uses a wall-clock boundary.
If warmup jobs still execute after that boundary, process CPU includes those
jobs but its per-completed denominator counts only measured arrivals. Conversely,
each worker's measurement counter starts at its first measured job. The author
was asked to expose the last warmup completion/overhang so overloaded warmup
cannot silently distort per-operation CPU. At minimum classify such runs and
retain the worker and whole-process accounting separately.

This does not invalidate the response-latency distribution: a fixed schedule
intentionally preserves backlog. It limits a direct CPU-per-operation comparison
unless the warmed steady state was reached or overhang is explicitly included.

### External server CPU and memory

The `--server-pid` parser uses the correct Linux `/proc/PID/stat` fields for
user/system CPU after the closing `)` of the command name. Ensure those fields
are actually readable in the executing namespace; a null value is unavailable
server CPU, not zero CPU. The same-time server delta plus process delta is the
comparable deployment boundary.

A wrapper must not measure server CPU across the whole harness invocation and
divide by measured completions: that would also include preload, warmup and
final full-data validation, which native process CPU excludes. Capture common
measurement boundaries or publish whole-invocation CPU separately. Server memory
must also be read independently; native `memory_before/after` includes the
driver's data and per-worker histograms.

### TTL mode scope

For `ttlread`, Nazo/baseline receive one absolute deadline computed before
preloading. Kevy/RESP receive a relative TTL at each individual setup insertion.
These expiration schedules differ by preload duration. The current oracle also
requires every value to remain present. Use a TTL longer than preload, warmup,
measurement and final validation and label the experiment as live-TTL reads.
Do not treat it as an equivalent concentrated-expiry workload. Such a workload
requires synchronized absolute expiry and a different expected-state oracle.

### Boundary event and sample scope

Background events include an event scheduled exactly at `measured_end` when the
period divides total duration. That event is fully counted through join even
though no new foreground arrivals remain. This is conservative cost accounting,
but disclose it when reporting checkpoint counts and all-work drain.

For very low rates and short intervals, there can be zero measured arrivals
despite positive CLI values. Exclude empty groups from comparison; guard division
by zero in any derived total-CPU field. At real campaign rates, independently
check that measured count equals the planned integer schedule. Fully drained
`offered` is inferred from executed iterations, so an external expected-count
check is a useful campaign acceptance gate.

## Author/root notifications

The CPU-start, warmup-overhang, zero-completion division and TTL-scope observations
were sent to the harness author and root before formal timing. The root was also
notified that external wrapper CPU must use the same boundary. No engine change
was requested and no existing measurement was reinterpreted as a confirmed win.
