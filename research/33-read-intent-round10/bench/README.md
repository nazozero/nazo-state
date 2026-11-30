# P10 read-intent complete-call harness

The exact formal configuration is [PLAN.md](../PLAN.md) and `../plan.json`.
Source/ELF qualification belongs to `../audit/FROZEN.json`; correctness admissions
and independent source/ELF reviews are recorded in `../audit/`. The initial
source-draft comment in main.rs records its origin, not the current gate status.
No P9/F9 measurements are assigned to this executable.

## Exact comparison

Both strategies use the same root crate and engine type. `baseline_keep` invokes
`transaction([a,b], ... Keep)` for atomic read-pair calls; `candidate_shared`
invokes `read_many([&a,&b], ...)`. Both consume the same real native values.
The other three public operations have no strategy branch. Actual mode dispatch
and the absence of whole-worker mode splitting are checked in `../audit/ELF_REVIEW.md`.

The dependency path is `../../..`. This is memory-mode timing, with separate
full-feature durable correctness gates on the root crate. It adds no production
benchmark feature, owner instrumentation or runtime mode to Store itself.

## Data and real four-role traffic

The default state has 65,536 keys, independent of worker count: 32,768 single
keys and 16,384 pairs. Each worker owns an equally sized subset of each writable
domain. Ordinary reads can select any key, and read-only transactions can select
any pair. Independent writes never touch pair keys; pair writes increment both
members together. This permits exact per-key final versions and detects fractured
pair observations without falsely requiring two separate ordinary reads to form
one atomic observation. It avoids special shared-key hotspots. Random keys may
still share physical shards, as in an ordinary sharded store.

The four public operations are:

| Role | Public API | Complete measured work |
| --- | --- | --- |
| read | `Store::read` | Borrow actual value, validate/consume it, release guard |
| write | `Store::update` | Observe current version, allocate/fill fresh Vec, replace, unlock, drop previous owner before return |
| read_pair | Keep transaction or `read_many` | One atomic observation, equal-version assertion, consume both native values, release complete guard set |
| write_pair | `Store::transaction` | Observe equal pair versions, construct two replacements, publish atomically, synchronous old-owner destruction |

`Payload` is deliberately not Clone. Its contents depend on key, version and
word offset. Normal performance reads validate key, version-dependent first and
last words and consume real bytes; `--pass verify` sets `--full 1` and validates
every payload word on every read. Every run also checks the entire payload and
exact expected version of every key after workers finish. Report those scopes
accurately: normal reads are not a full scan of each payload. `--full 1` can be
selected for an entire formal tier if full scan cost is part of its contract;
do not compare full and partial consumers as the same workload.

Single-key and pair writers have disjoint ownership within their own domains.
The write callbacks still run under the real engine locks; this design does not
replace atomic updates with blind precomputed stores. Concurrent readers overlap
all writers. Cross-worker overlapping writable transactions, duplicate query,
TTL, panic, all-shard, and owning-remove boundaries belong to the separate core
correctness suite, not a fabricated claim from this final-state oracle.

## Trace, warmup, lifecycle and measurement

All requests are generated before measurement. Each compact trace element uses
a u32 index (the total key domain is checked to fit u32); the actual element
size is emitted, avoiding an assumed Rust layout. Each block of 100 operations has
exact requested role counts, deterministically shuffled; key choices use a fixed
seed and phase salt. Per-worker trace digests and counts are printed. The u64
digest is a replay aid, not a cryptographic integrity hash; the runner must bind
source, args, plan, ELF and raw output using SHA-256.

Warmup uses the same role distribution as the formal phase, with its own trace.
Warmup writes are included in the final expected versions, while formal ops and
latency histograms exclude warmup. The default warmup is 100,000 calls per worker,
and formal phase is 4,000,000 calls per worker. All counts must be multiples of
100. This is a finite fixed-work experiment, not a fixed-arrival service test or
a sustained-duration SLO claim. The same pinned worker cohort runs both phases:
after mixed warmup each worker waits at a barrier, then enters measurement on
that same thread, preserving allocator and thread-local state. Main brackets
each phase independently. Warmup reports/histograms are assembled only after
both phases finish, so analysis does not sit between warmup and measurement.

Throughput and latency are separate passes. Before either phase, each pinned
worker allocates all of its measured role arrays with nonzero u64 values and
passes the initialized slices through black_box; every backing page is touched
outside the timed windows. Measured samples overwrite preinitialized positions
instead of pushing into previously untouched Vec capacity. Each latency sample encloses a full
public call including its callback and old-value retirement. Four exact
nearest-rank nanosecond distributions are emitted with complete frequency
tables. P99.9 is null below 100,000 samples for that role. An explicitly named
empirical order statistic remains available below that threshold. No subtraction
or censoring is applied. Full object destruction after final verification has a
separate timer; per-operation old-value destruction remains in each call.

Worker and process windows print six raw values in this order:

1. outer monotonic wall start;
2. CPU before;
3. inner monotonic wall start;
4. inner monotonic wall end;
5. CPU after;
6. outer monotonic wall end.

The warmup process bracket spans release through the all-workers-done barrier;
the measurement process bracket contains complete worker execution and joins.
Worker CPU brackets contain the request loops. Performance throughput uses the process
inner wall interval, which includes release barrier and joins. CPU/op uses raw
process CPU delta divided by formal public calls, including coordinator work.
No generator/coordinator/timer cost is deducted. The worker CPU/op is also
reported as a distinct scope. CPU qualification requires each worker CPU not to
exceed its enclosing wall window, worker CPU sum not to exceed process CPU, and
process CPU not to exceed enclosing wall times (worker count + one coordinator).
This memory harness has no server or background thread; extra allowed idle CPUs
do not relax that bound.
An unqualified row stays in the raw inventory and is not retried or repaired.

The optional `census` feature checks thread-local constructor/destructor deltas
around every public call and total lifetime balance after Store Drop. All
replacement calls must synchronously destroy exactly their one/two previous
owners on the calling thread; reads must construct/drop no owners. This is a
separate correctness admission, explicitly marked timing-inadmissible. It adds
atomics/thread-local checks and must never be enabled for formal performance.

## Hasher and source identity

`--hash stable` uses the explicitly supported generic API with
`BuildHasherDefault<DefaultHasher>`. It fixes hash values and shard routing across
processes, supporting direct baseline/candidate comparison. It is not the
production randomized hash configuration. `--hash random` uses actual
`RandomState`; seeds and physical routing vary per process. Both modes execute
the full real hash/lookup/lock paths and do not use cached locations.

The two modes are independent tiers. Do not pool them, compare median ratios
across them, or imply that stable-mode wins prove production-default absolute
performance. At least one ordinary negative-control condition and one mixed
read-pair condition should be repeated in the production RandomState tier if a
default API adoption claim is made.

## Exact plan and admission

The final plan has 16 conditions and 192 unique processes, including a
RandomState ordinary mixed20 negative control. See [the complete frozen matrix](../PLAN.md).
Each worker performs 4,000,000 measured calls; a 5% role therefore contributes
200,000 samples even with one worker, above the 100,000 P99.9 threshold.
The minimum role with four workers contributes 800,000 samples. Absent roles
have null percentiles. Every operation is one API call even when it touches two keys.

`../admit.py` performs twelve separate short correctness/census admissions.
Its exact commands, stdout, full-payload final oracles, input and ELF hashes are
retained in `../audit/admission`. These are not performance results. Compile the
normal executable and copy it before compiling the instrumented census variant;
formal runs must bind the normal ELF and may never use census timing.

## Isolation and decision

Build, benchmark process lifetime, and substantial compression/analysis must
hold `/tmp/nazo-state-round5-timing.lock`; never remove or replace its inode.
Coordinator pins to CPU0; workers pin to CPU1..N and abort if unavailable.
Store setup happens after coordinator affinity is established.

Use direct same-repeat candidate/baseline ratios and preserve all three values,
median and range. All ordinary 0-read-pair controls are necessary: the feature
cannot claim a universal throughput gain on paths it does not execute. Adding
read-only transactions can remove unnecessary write exclusion in those actual
read-only calls. The magnitude and impact on neighboring ordinary reads/writes
remain an experimental question. No stable read-pair benefit offsets repeated
ordinary throughput, CPU or write-tail regressions.

This focused plan does not run external Kevy/Redis/Valkey, open arrival,
CP I/O, all-shard hotspots, profiling, or physical crash experiments. It is a
targeted mechanism comparison with explicit general-traffic controls. The new
API requires a separate semantic proof and full root suite; no final-state or
census check alone establishes linearizability under arbitrary histories.
