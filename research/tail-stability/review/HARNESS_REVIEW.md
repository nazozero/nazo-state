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

## C0 final-source and fixed-plan delta review

Subsequent reviewed main-source SHA-256:
`6dafd1ffc20375debdb91ff0e458a77678b338bb615d0173314af5a8636da2d1`.
Published C0 source: `51b780acc063c5a5d9b55d2b107d75860e7ce448`, tree
`3a81434fcec854d93888b3e82d350b58b0baac56`; local compilation source was
`b773d5b43de18db186f505821bb8c94f9f41eca2` with the same tree, as recorded in
`results/build.json`. Both parent and candidate compile inputs bind the same
harness SHA. The engine delta is checkpoint guard mode plus documentation/error
wording; no normal-operation algorithm was changed by this research.

The author added independent expected arrival counts, foreground warmup overhang,
per-worker first measured starts, explicit zero-completion guards, and server
memory snapshots. The `ceil` count is correct for the half-open planned arrival
interval and is checked against completed loop iterations. Background intended
starts now satisfy **strictly before** the final endpoint; the earlier boundary
event observation above no longer applies. The reviewed `EXPERIMENTS.md` still
had one sentence saying an exact-end event was included; this documentation
mismatch was reported to root for correction without changing the plan.

### Fixed matrix audit

| Plan | Runs | Exact SHA-256 | Nominal warmup plus arrival time |
| --- | ---: | --- | ---: |
| `checkpoint-plan.json` | 30 | `ca9de6262cacea828b48df6702f9ce00b34dc1cc96fd31656fd58f3e917c84b5` | 372 s |
| `comparators-plan.json` | 39 | `987d8f4c722e67d620714f7a9f439e9d783af97d8ffa25e77b128533b933ecb2` | 381 s |
| `durability-plan.json` | 12 | `f294990ff5d2f168c289f29f64cbe9acc8cc89dc9ae1cf0d5abeade9e31f381d` | 252 s |

These times exclude preload, verification, shutdown and drain; they are not
campaign duration predictions. Every plan has unique run IDs. Parent/candidate
checkpoint cells match rate, duration, keys, payload, shards, worker count and
background period, with alternating pair order. Comparator order rotates and
no comparison cell silently changes offered rate for a preferred implementation.
The runner explicitly checks Redis/Valkey persistence, rewrite, I/O-thread and
lazyfree configuration, binds worker CPUs 0–3 and server CPUs 4–7, and constrains
each benchmark process to logical CPUs 0–7. It retains failures/timeouts and
refuses changed plans or executables when resuming.

The sample-count limits are material:

- Checkpoint read-only: 300,000 reads per run, enough for the harness's reporting
  threshold, not proof of stationarity.
- Checkpoint mixed20: 150,000 total operations; about 120,000 reads and 30,000
  writes. Writer P99.9 remains descriptive.
- Checkpoint split: exactly 90,000 reads and 30,000 writes per run. Both separate
  P99.9 groups remain below the gate.
- Comparator read/mixed20: 150,000 total per run. Mixed writes remain below the
  P99.9 gate.
- Hot mixed50: 180,000 total, about 90,000 of each kind; separate P99.9 groups
  remain below the gate.
- Durability mixed20: 120,000 total, about 96,000 reads and 24,000 writes; only the
  aggregate crosses the gate. It cannot certify stable durable-writer P99.9.

The 50k noop is rate-matched rather than otherwise identical to the checkpoint
read workload: it uses mixed20 and 64-byte values, while the checkpoint read
cell uses read-only and 256-byte values. There are no 6k/8k/10k noop rows. This
does not invalidate the interventions, but it limits claims that every workload
has its own identical scheduling-floor control. No latency subtraction is valid.

### Why the proposed CPU error shortcut is not a rigorous bound

The proposed expression

`B * (cpu_snapshot_late_ns + warmup_backlog_ns) / completed`

is not an unconditional bound on CPU-per-operation error in the C0 executable.
`snapshot_time` is read **before** `getrusage`; a control thread can be descheduled
after that timestamp and before the counter is sampled. For example, it can
record a 10-microsecond lateness, pause for one second while workers execute,
then take the CPU snapshot. The logged lateness stays small while nearly one
second of per-core CPU was omitted. Foreground `warmup_backlog_ns` also excludes
warmup-background spillover and the final warmup bookkeeping. External server
sampling has additional endpoint skew and tick quantization.

A rigorous bound needs actual sampling brackets and an explicit target interval.
For process concurrency at most `B`, true CPU counter `C(t)`, desired wall-time
interval `[T0,T1]`, and actual counter samples inside brackets `[a0,b0]` and
`[a1,b1]`, the interval-accounting error is bounded by

`B * (max(|a0-T0|, |b0-T0|) + max(|a1-T1|, |b1-T1|)) + Q`,

where `Q` bounds counter quantization. Divide by the same completed count only
after obtaining this CPU-time bound. This follows because CPU time over any
wall-time interval of length `d` is at most `B*d`. Use maximum simultaneous
logical CPU availability, not average cgroup quota or an unverified physical
core count. The runner's 0–7 restriction supplies a conservative `B <= 8` for
the controlled process tree, provided no code widens its inherited affinity.

That bound concerns a **wall-time CPU interval**, which intentionally may contain
residual warmup work. To estimate the CPU of a particular request cohort instead,
one must additionally account for all cross-boundary work and shared batching;
foreground last-warmup API return is not a complete cutoff. For an exported
counter with four endpoint components rounded independently to quantum `q`,
`4*q` is a conservative quantization allowance; `/proc` tick granularity is much
coarser than microsecond `getrusage` formatting. Quantization and sampling skew
cannot be set to zero merely because a CPU qualification flag is true.

Root accepted this review **before the formal matrix began** and requested a
measurement-only revision: retain raw counters, bracket the actual process and
server reads, and add measured calling-thread CPU for foreground and background
lanes. The C0 eight-row smoke remains a preflight record; it must not be silently
mixed with a new harness executable or upgraded by the shortcut above.

### Review of the proposed calling-thread CPU definition

For the actual Nazo byte workload, the worker threads and the explicit checkpoint
thread execute all in-scope engine work. The core has no hidden runtime executor
or background worker; caller-driven group commit executes WAL write/sync in an
invoking worker. Replacement old-value destruction completes inside `e.apply`;
checkpoint temporary buffers, operation references and guards are destroyed
before `e.checkpoint` returns. Ending counters after the loop includes these
costs. Captured Arc handles and histogram metadata can drop after a worker returns,
but they do not destroy the store while the main thread still owns its Arc;
whole-store teardown remains explicitly outside scope.

The sum should be called **CPU in the measured calling-thread intervals**, not
exact per-request CPU attribution. At a warmup boundary, a group-commit leader
whose own call belongs to warmup can synchronize a batch containing a measured
call from another lane, or the reverse. The timestamps and original process
counter remain necessary to identify this crossing. With no background spillover
or mixed-cohort batch, the interval sum captures all native engine work for the
measured calls plus their charged worker instrumentation. Redis/Valkey client
thread sums do not include server work and must not be presented as total native
or deployment CPU.

## Final pre-measurement acceptance — measurement revision and I/O controls

**Accepted for the declared finite experiment**, with the scope and statistical
limitations above. This final review occurred before root started the formal
matrix. It modifies no compiled input, workload, arrival trace or plan.

Final reviewed identities:

| Input | SHA-256 |
| --- | --- |
| `bench/src/main.rs` | `de4c05062fd252d0f06613a975704fb87d64eca23168b7ef26e79d5c5ca683b6` |
| `run_campaign.py` | `3e38400489b1944c29ac64923c2c37b4777a3128d4b6ea013a22563037d88f55` |
| `EXPERIMENTS.md` | `f4c9c324ab1db53c317e7a6555e05ad44d4f445ce9f0c6031f107d0d9329c873` |
| Updated `comparators-plan.json` | `cae60387098877ad686d92cbbf997300deeff1a1ba82e7a4083d9fcfa1ee11e2` |

The checkpoint and durability plan hashes remain exactly those in the preceding
table. The final matrix is **30 + 51 + 12 = 93 runs**. The comparator plan's
nominal warmup plus arrival time becomes 513 seconds; this still excludes setup,
drain and teardown. The earlier 81-run plan and C0 executable are historical
preflight inputs, not the formal matrix's final identities. Root must bind the
new parent/candidate executables to this exact revised harness before timing.

### Measurement delta accepted

The four actual counter reads now have `Instant` brackets around the complete
sampling calls: process before/after and optional server before/after, all in
the measurement epoch's time coordinates. This makes control-thread preemption
inside a sampling call observable rather than incorrectly attributed zero
uncertainty. Server availability remains explicit. The original raw counters,
warmup-overhang fields and conservative qualification flag remain unchanged.

Foreground calling-thread CPU remains defined by the existing first-measured-job
counter. Background lanes now start their counter immediately before their first
event whose **intended** time belongs to measurement, and end after the complete
fixed background schedule and its bookkeeping. A background lane with no measured
event contributes zero. The code sums foreground and background CPU separately
and together, while exposing foreground/background raw thread-usage rows for
independent recomputation. The sum is emitted as native CPU only for native
engines and as client-only CPU for RESP; it cannot silently omit a server and
still present itself as deployment CPU. Division by zero is guarded.

The accompanying scope string explicitly names calling-thread interval
attribution and the group-commit warmup-boundary limitation. This addresses the
CPU review without deleting unfavorable measurements or modifying the workload.
Raw process CPU, calling-thread CPU and external total CPU answer different
questions and must remain separately labeled in the final report.

### Twelve strong server controls accepted

The new one-I/O-thread rows are paired with each existing Redis/Valkey read and
mixed20 row, for both servers and all three repetitions. Independent structural
checks verified all twelve pairs are adjacent, identical in every workload field
after excluding the run identifier, note and I/O-thread selector, and reverse
their within-pair order on odd repeats. There are 51 unique comparator run IDs.

The runner delta only removes `server_io_threads` from benchmark CLI arguments
and applies it to the server's expected `io-threads` setting, defaulting to the
previous four. Existing `CONFIG GET` equality validation therefore verifies the
new setting too. Server CPU allocation remains CPUs 4–7 even for one I/O thread;
this compares an explicit thread configuration under the same available CPU
budget, not a newly reduced CPU allowance. Both configurations must remain in
the report; neither the fastest single repeat nor only the unfavorable server
configuration is an appropriate comparator summary.

`EXPERIMENTS.md` now correctly states end-exclusive background scheduling and
the revised CPU scope. The per-operation P99.9 sample-count limits and partial
noop coverage are unchanged. No further matrix expansion or implementation
change is required by this review.
