# Independent measurement and report review

Reviewer: the contract/review agent, separate from the native implementation
author and benchmark/runner author. This review reads the actual executable
source and experiment contract, then recalculates retained aggregates with
`independent_measurement_audit.py`. It does not import, execute, or use the
implementation of `scripts/audit_measurements.py`. Hashing that file as one
member of the frozen source manifest is only an integrity check.

The comparative campaign is exploratory for the observed guest. This is not
an independent performance rerun, a new machine admission, or an approval to
merge into main. The independently reviewed API/protocol limits remain in
`CONTRACT_AND_COMPATIBILITY.md` and `CODE_REVIEW.md`.

## 1. Source and semantic admission

The final measurement source checkpoint is
`e6365ab504eba8e254b7bf10d09a447700c22b2b`. The library reviewed for this run is
SHA-256 `f9bad4eee54bd74f2201d5ea180335f433ed3d5247ac3494f0936623c418be27`;
the benchmark is
`a279895e34ed6dd3e25db91511f29731643cfea15f3c364b01b2e73528f3f2da`.
The machine-code receipt identifies one four-backend executable with SHA-256
`66f9b6ea96909a8e859904441d9beea75f978a6da4c4d9468482a3b8a2134608`.
The arithmetic audit separately checks the complete measurement manifest
against both this commit's Git blobs and the current measured files, and
checks the executable bytes against the campaign receipt.

The production control is the actual `nazo_state::Store` dependency, with
production sources and root Cargo files unchanged from
`306d40af3cbf2fa591ddc7735064078ce2000903`. Each backend receives identical
keys, hash/routing, callback code, initial value versions, payload sizes and
operation patterns. The 16-shard directory keys are generated in equal-sized
groups and their home shards are checked before timing. A client is acquired
once per worker; participant registration is outside the operation loop.

| Backend label | Protection and representation actually paid |
| --- | --- |
| `candidate` | LOOKUP announcement, exact Node projection for point reads, local writer admission/drain, and exact synchronous native death where needed |
| `scoped` | Same native Node/map layout; LOOKUP held for the entire point-read callback; writer drains it, with no redundant exact death scan |
| `same_layout_lock` | Same native Node/map layout under a local RwLock; no unused per-shard permission slots or exact death scan |
| `baseline` | Actual production local RwLock and inline native table records; no candidate Node allocation is imposed on this stronger control |

Ordinary writes construct a fresh non-Clone Vec/String value from the once-run
callback's current version, publish it, and finish normal old-value destruction
before returning. Paired writes use the real two-key transaction API. Paired
reads also use that API with two Keep changes and consequently acquire the
ordinary exclusive transaction footprint in every backend. They do not use a
cheaper, newly invented snapshot read. All-Keep returns before retirement
staging in the local implementation.

The benchmark is admitted under the ordinary callback-scoped state contract.
It does not charge every operation for a full snapshot, historical expected
View, or long-lived escaping guard. Exactly-once callbacks, declared-key atomic
transactions, synchronous retirement, and native lifetime remain paid. The
separate paused-reader/owning-return tests cover progress and retention facts
that are not injected as timed delays in this campaign.

## 2. Workload interpretation

The matrix has 14 declared conditions, four variants, three repetitions and
two distinct passes: 336 processes. It is a targeted matrix, not a factorial
experiment. In disjoint point writes, writer `w` uses shard `2w`; paired writes
also use `2w+1`. Different writers therefore have actually disjoint shard
footprints. Hot writes all use shard 0, or the pair 0/1.

The pre-freeze review found that mixed writer 0 initially used the hot target
even on its nominal private operation. This was corrected before the recorded
campaign: mixed private operations use group `writer+1`, while hot operations
use group 0. Each complete ten-operation writer cycle now contains nine hot
operations and one truly private operation. A last partial ten-operation cycle
can leave a small finite count imbalance. Mixed point readers perform nine
hot operations and one deterministic full-key sweep step; a sweep step can
itself select the hot key. Thus the reader rule is specified as an access rule,
not a promise that exactly 10% of observed reads miss the hot key.

Point readers in disjoint cases sweep all resident keys, rather than only
writer targets. Increasing resident key count therefore changes the read
working set as well as directory size. In the seven-reader no-writer hot
condition all readers use the same native value. It isolates a useful local
reader-admission case, not a general application distribution.

Every new payload buffer is initialized with a nonzero byte. The final native
assembly inspection reports retained allocation/memset, native byte loads,
String loads and frees in the actual binary. That inspection was performed by
the harness author and is labeled accordingly in `sources/ELF_REVIEW.md`;
this review does not turn it into an independent instruction-count measurement.
The read callback consumes one indexed payload byte and one String byte.
A 4-KiB payload therefore increases construction/destruction work and memory
footprint, but does not turn every read into a 4-KiB traversal.

At the end, `total()` reads every key's version and checks the total version
increment. Timed reads separately check their selected payload byte and String
byte. This is not a final exhaustive scan of every byte in every native value.
The assertions and native tests are useful correctness checks; preserved sums
alone are not a proof of every concurrent history's linearizability.

## 3. Exact time intervals

Each worker first finishes 32 warmup operations. The coordinator waits until
all workers are parked, reads the initial version sum, sets one common
`OnceLock<Instant>`, and releases the start barrier. Warmup, initial construction
and the first version scan are outside the following measurement intervals.

For role `r`, let `n_i` be a worker's measured completed operations and `t_i`
its finish time measured from that common epoch. The reported role rate is

\[
R_r=\frac{10^9\sum_{i\in r} n_i}{\max_{i\in r}t_i}.
\]

This includes startup lag and completion of the final operation block. A role
with no worker reports zero operations, elapsed time and rate. Throughput
deadline checks happen between blocks of 64 reader operations or 16 writer
operations. Actual role elapsed time is used, so a blocked final operation or
block overrun is not discarded. The reader and writer denominators share the
same start but may have different ends; their independently computed rates
must not be added and described as an exactly common-end interval.

The lifecycle interval runs from the same epoch through worker completion,
thread joins and Stats merging, a final all-key version scan, and destruction
of the remaining backend/native values. Its completed-write rate divides
completed writes by this larger interval. It includes the destruction endpoint
but does not include initial map construction or warmup. `phase_ns` includes
joining/merging after the last worker; `validation_ns` and `drop_ns` report the
subsequent phases separately. Minor timestamp/bookkeeping gaps remain between
those phases. Sorting latency samples and printing JSON happen after the
lifecycle endpoint.

Whole-process wall time and user+system CPU time surround the entire child
process and include setup, pinning, warmup, validation, teardown and result
formatting. They are process metrics copied into each role's summary, not three
different CPU expenditures. Summing them across reader/writer/lifecycle rows
would triple-count the same process.

There is no deferred retirement queue in these timed implementations. Each
ordinary update's sampled service interval includes its synchronous cleanup;
the final Store drop accounts for current resident values. The lifecycle
denominator should not be described as paying an otherwise hidden historical
collector backlog.

## 4. Sampling and statistical meaning

Throughput processes do not take a service timestamp per operation. Latency
processes time every writer operation and an approximately 1/16 deterministic
xorshift-selected subset of reader operations. Sampling decisions occur before
the service timestamp. The measured interval surrounds the complete operation;
its timer overhead remains included. Pushing a completed sample into the
worker's Vec occurs after the service timestamp, but the work and occasional
sample-vector allocation still affect offered load and process/lifecycle time.
Consequently throughput from a latency pass is not interchangeable with the
separate unsampled throughput pass.

Each process pools its worker samples within a role, sorts them, and selects
order statistic `floor((sample_count-1)*q)`. Its maximum is the largest retained
sample, not a statistically bounded maximum. Cross-run summaries take the
minimum, median and maximum of three per-run statistics. They do not pool the
three runs' raw timestamps or imply a confidence interval. A P99.9 with a small
sample count has a correspondingly sparse upper tail; all counts must remain
available beside any tail conclusion.

These are closed-loop saturated worker measurements. A slow operation delays
that worker's subsequent operation, so there is no independent arrival process
or external queue. No open-loop service SLO or queue-latency guarantee follows.
Writer and reader rates must be considered together in mixed conditions:
reader latency observed under a much lower completed writer rate does not
isolate an improved reader implementation.

The compact raw file retains exact stdout, metadata and its hash for every
process. Stdout contains operation/sample counts and already-reduced per-role
quantiles, not individual latency samples or per-worker operation counts.
Independent review can therefore reconstruct all cross-run aggregates and
check quantile order/count/endpoint consistency. It cannot recalculate the
within-process percentiles or regenerate exact pooled reader xorshift sample
counts from total role operations. The writer sample count is fully checkable:
it must equal that latency process's completed writer operation count.

## 5. Independent arithmetic procedure

`independent_measurement_audit.py` parses each retained exact stdout afresh. It
checks the fixed condition set, seed-derived condition order, backend rotation,
throughput/latency order, every command and return status, and all three role
rows. It verifies the common parameter fields, successful pinning/admission,
operation block divisibility, common-epoch/deadline bounds, sample rules and
both rate equations including six-decimal output rounding.

For every child it independently checks

\[
v_{before}=32Wf,\qquad
v_{after}=v_{before}+f\,n_{writer},
\]

where `f=1` for point operations and `f=2` for paired transactions. It also
checks that the lifecycle completed-write count equals the writer role's count,
that worker endpoints precede the join phase, and that the lifecycle interval
covers the reported phase/validation/drop durations and fits inside process
wall time.

The review computes its own sorted-three-element minima, middle values and
maxima for every numeric field, including process CPU/wall metrics, and compares
every cell with `summary.csv`. Decimal comparison preserves exact integer
counts instead of passing them through a floating-point representation. The
result includes a digest of all independently computed aggregates, input/source
hashes, validation counts and raw-derived compact comparison tables.

Reproduction, after a complete receipt exists:

```sh
python research/local-frontier/review/independent_measurement_audit.py \
  research/local-frontier/results/campaign \
  --out research/local-frontier/review/measurement_audit.json
```

## 6. Observed campaign and arithmetic verdict

**PASS for the stated source, semantic and retained-aggregate checks.** The
frozen campaign finished all 336 processes in 150.858276191 seconds. The
independent program returned success and wrote `measurement_audit.json`.
No benchmark was rerun by this reviewer.

| Independently checked item | Result |
| --- | --- |
| Process order, arguments, statuses and exact stdout hashes | All 336 match |
| Role records | All 1,008 admitted; no missing or duplicate role |
| Source manifest | All 15 files match both recorded Git blobs and current measured files |
| Production Baseline and executable identity | Match fixed Baseline and recorded binary SHA-256 |
| Role and lifecycle rate equations | All 2,016 match six-decimal formatting |
| Warmup and final version equations | All 336 match |
| Three-repeat summary groups | All 336 present |
| Numeric, empty and repeat-count summary cells | All 26,544 match |
| Within-process percentile reconstruction | Not possible from compact raw; not claimed |

Input raw SHA-256 is
`eb4eb48f69cdcec1d54cbb50d725cf34b106ff4bf4ee081af68a1970a1d377c2`.
Summary SHA-256 is
`b976440af1b372dd5bc5e1060904a5a1fc77f15af0906d5056fbc9d2780e4b4c`.
The independent canonical aggregate digest is
`bc826d7ba4b499e1db23b16a0ef9b2d50866d66569c5353215300bd933c92733`.
The machine-readable audit also binds its own script and receipt hashes.

The following are independently reconstructed per-role medians in **million
operations per second** from the throughput pass. Reader and writer medians
are separate statistics and need not be from the same repeat; the retained raw
records preserve each actual joint operating point.

| Condition / role | Projected | Scoped | Same-layout lock | Baseline |
| --- | ---: | ---: | ---: | ---: |
| Seven readers, one hot key / read | 285.847 | 321.667 | 8.916 | 9.082 |
| Four disjoint writers, 1,024 keys / write | 61.891 | 59.784 | 65.116 | 84.774 |
| Three readers + four disjoint writers / read | 2.486 | 2.608 | 9.296 | 9.365 |
| Same condition / write | 28.950 | 28.697 | 26.774 | 35.143 |
| 4-KiB payload, mixed disjoint / read | 1.990 | 1.711 | 7.186 | 6.938 |
| Same condition / write | 15.526 | 18.256 | 13.566 | 14.368 |
| Hot two-key transactions / read transaction | 2.712 | 2.489 | 0.034 | 0.037 |
| Same condition / write transaction | 0.204 | 0.424 | 0.035 | 0.034 |

These observations support retaining a narrowly useful distributed admission
path, particularly for hot pure reads. They do not support replacing the
production Baseline with the projected prototype generally. For the hot
read-only case, Scoped ranged 315.527–332.176 Mops/s versus Baseline
8.708–9.157 Mops/s across the three runs. In the ordinary mixed-disjoint case,
the candidate was worse on both role medians, and even its best observed read
and write rates remained below the corresponding Baseline minima. The 4-KiB
case instead changes the attained read/write balance; its higher writer median
comes with much less reader progress and is not a Pareto improvement.

Hot paired transactions are a distinct useful result, but their reader
operations acquire **writer gates** through the transaction API. They never
use the point-read permission projection. Projected and Scoped have the same
principal protocol in this workload; differences between their observed
read/write splits cannot be attributed to an exact-projection mechanism.
The correct comparison is the full local gate/transaction path under the
observed competition, with all achieved role rates and reversals retained.

Latency and schedule observations also bound the conclusions:

* Reader latency runs retained between 88 and 6,260,594 samples; nine runs had
  fewer than 1,000. The minimum was the same-layout-lock 4-KiB run at repeat 2;
  Baseline in that condition/repeat had only 185. All three hot-pair reader
  runs for both locking variants also had fewer than 1,000 samples. These
  P99.9 order statistics do not establish a stable extreme-tail advantage.
* Writer latency runs retained 8,000–13,961,088 samples. The largest observed
  writer service was 109.529 ms in the same-layout-lock disjoint-pair run;
  the largest observed reader service was 39.836 ms in the Baseline large-map
  mixed-disjoint run. These are observed maxima, without causal attribution
  to allocator, scheduling, or the protocol from these data alone.
* Maximum role startup lag was 16.818 ms for readers and 25.891 ms for writers.
  Maximum deadline overrun was 99.424 ms and 104.816 ms respectively. Those
  intervals are included in the real denominators, rather than silently
  replacing them with 400 ms. The extreme repetitions remain in all aggregates.
* Fresh PMU probing failed with errno 2 in this guest. Guest affinity was
  CPUs 0–8; physical exclusivity and NUMA placement were unverified. No
  counter-based causal performance claim is admitted.

The campaign report `sources/MEASUREMENT_REPORT.md`, SHA-256
`d29774c5f33e30229357e0e8da81a2b057b72c70efd63aa06a2d12c38ede3ed7`,
was separately checked against exact raw stdout: all 14 throughput rows,
22 range/tail rows and ten lifecycle rows matched, including 298 displayed
numeric entries and 28 absent-role markers. Its per-process aggregate-operation/CPU-second claims were
also independently recomputed before taking the median: Scoped/Baseline are
4.457/7.184 million for ordinary mixed-disjoint and 0.419/0.056 million for
hot paired transactions. The report now explicitly distinguishes projected
progress capability from the ordinary state contract and states that paired
reads do not use projection. No numerical or interpretation blocker remains
in that report within the stated exploratory limits.

The arithmetic/report verdict applies to these retained observations. A later
inline-layout experiment has a different source, representation and evidence
set and must remain separately named; this report sign-off does not pre-admit
its numerical conclusions.

## 7. Limits that must survive interpretation

Only three repeats and partial four-variant order rotation are used; this is
not a complete Latin square. Keeping reversals and range information matters.
Pinned guest CPU identifiers do not establish physical exclusivity, NUMA
placement, physical topology, stable frequency or lack of co-tenants. The
receipt's fresh PMU result governs what counters are available; source/assembly
inspection alone cannot establish cycles, cache misses or coherence traffic.
The existing #35 hardware gate is unchanged.

A same-layout control is necessary for attributing protocol costs but does not
replace comparison with the production Baseline, which avoids the extra stable
Node allocation. A result against the same-layout control alone cannot justify
replacing that Baseline. The eventual decision should retain a measured useful
local mode and decline unnecessary complexity. Originality, a unified MCAS
story, universal superiority and production readiness are not conclusions that
this targeted guest campaign can establish.
