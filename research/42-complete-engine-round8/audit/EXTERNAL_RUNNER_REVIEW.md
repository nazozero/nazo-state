# External runner and complete-path comparison review

Reviewer: Q-restoration / retirement-census agent. This reviewer did not author
the external benchmark, its runner, the RESP adapter or its qualification script.
The review reads those sources and the independent P semantic review. It does
not execute a performance workload or rebuild the benchmark. The independent
saved-data checker is `verify_external.py`; writing that checker is not itself
acceptance of observations that have not yet completed.

**No remaining source-level blocker was found for the finite, restricted
comparison below.** This verdict does not promote the retirement candidate or
erase the adverse native results in `NATIVE_RESULTS.md`.

## Final inspected identity

| Input | SHA-256 |
|---|---|
| `run_external.py` | `81a02181a68d2761f0a6a0df863bd971c0457a23ea593f33efe5c5df98eb5e31` |
| `bench/src/main.rs` | `b873fb7386a3b99b66017cecae877cf4506a7dbfe977ef4993f42287a18fef84` |
| `bench/src/config.rs` | `1bb4b81db246aa6c90d61302bd962306a5ec026a2b08f0ff5237b50652bde5bf` |
| `bench/src/engines.rs` | `e67b13a08a73b814f841757315681d04a6efcdf64f98ba80dba53546eb25bfb8` |
| `bench/src/resp.rs` | `b2327535505a35f5969e6df00821b1d27d48f4543cb862042c6c1ede36732125` |
| `bench/qualification-final.json` | `c657c5b7b55b836d8de87387c46aac536b224d988de0a1aeca89f5b371264a25` |
| `bench/build-final.json` | `00d3192a3f58fa434aa74c1c7c68a11809513fb43e3ae6931aeac9b6d24837b2` |
| Qualified benchmark ELF | `eecf462bc55ace653be0c1639999e5ba80f1b20a8686bb4d5ca05bec9e1587b4` |

The source-bound final qualification contains 64 successful cases. The prior
ELF `bb4f4403...` preceded the explicit append-only correction and is not the
executable admitted by this review. Its historical qualification remains earlier
evidence, not proof of the final configuration.

## Finite matrix and pairing

The original 540-process plan gained one specific deployment control before
measurement: server pipeline I/O threads 1 versus 4 within the same five-CPU
affinity. The final plan contains **564** processes:

| Suite | Conditions per repetition | Repetitions | Processes |
|---|---:|---:|---:|
| Primary: six engines, five workloads, 1/4 workers, two passes | 120 | 3 | 360 |
| Safely-live TTL and generator controls | 12 | 3 | 36 |
| Embedded shard controls | 24 | 3 | 72 |
| Redis/Valkey pipeline 32, read/write, I/O threads 1/4 | 16 | 3 | 48 |
| Four durable engines, changing writes, 1/4 workers, two passes | 16 | 3 | 48 |

The manifest, not an earlier narrative process count, governs completeness.
Each suite retains three deterministically shuffled blocks and fresh child
processes. CPU affinity is the same guest set `{0,1,2,3,4}` for the load workers,
embedded maintenance and owned server. The shared lock coordinates participating
experiments; it does not reserve physical hardware or exclude unrelated tenants.

Pairing means the same repetition, operation contract and input-generation rule.
Time-bounded executions perform different operation counts, interleavings and
possibly different finite mixed-write fractions. Native default hash seeds also
vary by fresh process. These are actual default-engine paths, but the paired
observations are not equal-length identical instruction traces. Every report
must keep the actual read/write counts and every repeat. Three repeats do not
establish statistical significance.

The primary shard count is 256. The bounded 1/16-shard transaction and 64-shard
read controls are separate configurations, not an exhaustive search for every
engine's best setting. The server pipeline tier uses idempotent version-one
`write`, whereas primary writes are `changing_write`; it cannot be relabeled as
the same mutable-write workload merely because both send SET.

## Public operation and timed phase

The three Nazo controls share one adapter and linked executable, while importing
actual Baseline, exact F7 and current Store sources. Kevy uses its public borrowed
read callback and copied byte-write API. Redis/Valkey paths include request
encoding, TCP loopback, server parsing/execution, reply transmission and client
validation. Thus the cross-product byte tier compares application paths under
the declared deployment contracts. It cannot attribute the TCP gap to a hash
table algorithm, and it does not erase the distinct lifetime contract of generic
non-Clone native values.

An accepted write includes allocation/copy, the public insertion and synchronous
old-value retirement. Nazo copies input before its write lock; pinned Kevy copies
inside its shard write path. This is an implementation distinction present in
the measured APIs. Neither adapter lends the other a reused Arc or skips a copy.
`changing_write` gives each worker disjoint key ownership and alternates complete
payloads with warmup counts carried forward. It therefore changes every accepted
write without a shared oracle lock; it does not test multiple writers racing on
the same key. `mixed50` and churn retain their documented idempotent SET behavior.

Tx2 performs one real isolated +1/-1 pair through each engine's suitable API.
Kevy acquires all shards when multiple shards are configured; the harness does
not replace it with an incorrect single-shard atomic call. Server Lua performs
both increments. Counts are transactions, not individual increments. Churn is
one completed GETDEL+TTL-SET pair and carries no atomic-pair claim.

Throughput and latency are separate processes. The throughput phase includes
input generation, class selection, oracle bookkeeping, checksums, full public
operations, completion delivery, sampling and active maintenance. Its denominator
extends to the last completed worker and, where present, the joined embedded
maintenance tail. Setup, prefill, warmup, final full-state scans and teardown are
outside the operation phase; therefore this tier is not a full construction-to-
destruction lifecycle total. The native lifecycle matrix addresses a different
question and remains separately binding.

Per-operation latency starts immediately before the public adapter call and
ends after it. RNG, key selection and post-call oracle bookkeeping are outside
that individual sample, although they remain charged to phase throughput/CPU.
Latency is closed-loop service time; pipeline samples whole-batch completion.
The 32-command batch count increases completed operations by 32 but increases
histogram samples by one. No batch percentile may be divided by 32 and presented
as an individual request percentile. Saturated CPU/op does not imply lower CPU
at the same offered arrival rate or a fixed-arrival queueing SLO.

## Histograms, final-state evidence and resource arithmetic

`hdrhistogram` 7.6.0 is locked in Cargo. Its positive-quantile implementation uses
the ceiling rank and reports the inclusive upper equivalent bucket. The saved
three-significant-digit populated buckets allow independent reconstruction of
P50/P95/P99/P99.9 and max. They retain a quantized distribution, not every original
nanosecond observation. A normalized P99.9 requires at least 100,000 samples;
low-count raw values remain in evidence but are ineligible for headline ratios.
Per-worker sample counts are separately checked. Quantiles from different runs
are summarized as run quantiles, never silently pooled.

Memory latency passes run for 2 seconds in-process and 8 seconds for servers to
reach useful sample counts. Durable latency is predeclared at 90 seconds with
one worker and 50 seconds with four. These are not favorable-run extensions.
They also mean maxima and opportunities for rare scheduler events do not have
equal observation durations. Actual durations and sample counts must accompany
tail comparisons, and missing sample eligibility cannot be repaired by selecting
a later favorable retry.

Every successful child checks every terminal key's full payload or signed net
counter. The timed read fingerprint checks identity/version endpoints and length;
it does not hash every byte. The `verify` qualification and final full scan cover
the stronger payload check. The terminal model is not an independent concurrent
history linearizability proof. Warmup histories and final full values are not
exported, so the offline checker must not claim to replay those state checks.

Client CPU uses the process CPU clock, server CPU the owned PID's proc ticks.
The report's CPU/op adds those two values. Worker CPU sums provide a separate
cross-check, not a substitute for process CPU. Endpoint RSS/PSS must exist;
missing values cannot become favorable zeroes. Sampled client/server/combined
peaks include datasets, per-worker delta arrays, histogram allocation, allocator
retention and runtime. They do not equal net engine bytes per key. Lifetime
VmHWM inconsistencies must be retained rather than repaired into a monotonic
sequence. Page cache and arbitrary descendants remain outside this direct-PID
accounting scope.

## Durable boundary and the corrected rewrite risk

The review identified that default Redis/Valkey AOF rewrite can fork a child in
a long pass. Direct-PID accounting would then omit the child's CPU and memory,
not merely underestimate a memory peak. Pinned source confirms Kevy 7.0.0 also
has an automatic rewrite policy, but its checks occur in the background reaper
or `Store::tick`. This adapter selects manual reaping and never calls tick in
the permitted durable write workloads. Nazo checkpoint is also an explicit call
not invoked by the tier.

The author corrected the mismatch before formal measurement by setting and
reading back `auto-aof-rewrite-percentage=0` on both servers. Final qualification
confirms that setting. The resulting common tier is **append-only successful
writes with synchronous persistence and no automatic compaction**. It does not
measure steady long-term log size, rewrite pauses, compaction CPU, or sustained
bounded-storage operation. The earlier default-rewrite configuration must not
be described as the final measured setting.

The configured Nazo sync path, Kevy Always mode and server AOF/always settings
are admitted for successful byte writes. Full clean-reopen validation occurs
after the phase; Kevy's final explicit sync and server clean shutdown are outside
the timing. Clean reopen therefore cannot prove sync-before-ACK or crash survival.
The separate process-kill ACK-prefix witness, source ordering and failure tests
are different evidence. None equates arbitrary I/O-error publication, generic
durable transactions, power failure or device-cache behavior across all products.

## Runner ownership, failure preservation and offline acceptance

Before measurement the runner binds all source/control/Cargo inputs, qualification
and build receipts, compiler text, benchmark ELF and both server ELF hashes.
Inputs are rechecked before every child. Each observation starts a fresh session;
on timeout the runner kills only that child's owned process group, including its
disposable server, then captures output. It does not use process-name kill rules
or touch an existing user server. Server INFO PID is checked before initialization.

Every child stdout/stderr is flushed and fsynced to the observation stream before
its success is accepted. A nonzero child or timeout leaves a failure record and
stops the suite. Completed success receipt and gzip are written only after the
manifest is exhausted. Malformed stdout or failed oracles also stop completion;
an unfinished suite must never be reported as full merely because its successful
prefix looks good. Available-space waits occur before starting another engine;
they cannot guarantee that unrelated writers will not exhaust storage later.

`verify_external.py` independently transcribes the finite matrix and checks
manifest/argv identity, all source and qualification bindings, operation-class
partition, worker sums, actual wall denominator, CPU arithmetic, all saved HDR
buckets and eligible quantiles, memory endpoint/peak relations, effective server
settings, oracle/reopen receipts and same-repeat ratios. It preserves every
accepted row and all unfavorable distributions; any incomplete, malformed or
failed evidence prevents whole-suite acceptance. It also reports server I/O
thread 4/1 ratios separately. There is no benchmark invocation, rebuild,
generator subtraction, best-repeat selection or automatic promotion step.

The P reviewer separately read the checker without executing workloads and found
its 564-cell plan, HDR bucket/rank rules, accounting and same-repeat grouping
consistent with the harness. Their reporting correction was adopted: mean core
usage, the client/server CPU components and unequal-duration maxima are labelled
descriptive rather than automatically treating a smaller value as a win.
