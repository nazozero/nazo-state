# Independent measurement review of the corrected campaign

## Verdict and evidence identity

The corrected campaign is accepted as **bounded exploratory timing evidence**
with the restrictions below. It does not establish a production-engine speed
claim, a stable hardware-independent ranking, or measured coherence traffic.
No benchmark or compilation was run by this final review; it read the source,
receipts and completed CSV files and independently recomputed their hashes.

| Item | Fixed identity |
|---|---|
| Source checkpoint | `e7817ec3de33b4545d87cc2f4b64adbbe0f83722` |
| Benchmark binary SHA-256 | `6963f9695aa5d03c7da4036b7a7e3171cec595227bcf852a8fbca0fb58a3c8d4` |
| `runs.csv` SHA-256 | `e5fe715107ecd3fbb32625cc31b1bd963f9e260b5511bb6ad7e5cb4d9848ff4b` |
| `summary.csv` SHA-256 | `bd5cebdede8cd1a2c9a638639323e959649477da870d88ec9686869cc2b4e0a7` |
| Completed runs | 18 subprocesses, three repeats of six modes |
| Data rows | 777 run rows, 259 summary rows, exactly three repeats per case |
| Campaign settings | 500,000 sequential throughput operations, 120 ms concurrent windows |
| Compiler | Rust 1.100.0, Edition 2024, LLVM 23.1.5 |

Every campaign source hash matches the reviewed file. Every source shared with
`results/verification.json` has the same hash there. The actual binary matches
the receipt and the final independent `benchmark-assembly-audit.json` entry.
The campaign's recorded dirty paths are result/receipt files, not benchmark
source edits. All subprocesses returned success, all recorded affinity flags
are true, and all numeric timing/rate/retry fields are finite. CSV hashes match
the final receipt. These checks establish which experiment ran, not that its
environment was stable.

The rejected earlier campaign is retained in `rejected-campaign.json`. Its
unescaped local sequence-counter accesses were optimized out. Its timings
must not be combined with this campaign or used in any comparative claim.
The corrected code black-boxes backend receivers at the operation boundary.
The final binary was independently disassembled for the actual `Sequence<7>`
unsampled read and write loops, confirming both version accesses, seven
payload accesses, validation and store ordering. This is substantially stronger
than inspecting detached atomic wrappers. The audit explicitly covers that
critical loop; it is not an exhaustive proof about every benchmark variant.

## What the recorded metrics mean

The sequential throughput pass has no per-operation clock reads. Its
`ns_per_op` is elapsed wall time divided by completed operations, including
loop bookkeeping, checksums, parameter/address work and the backend operation.
It is a useful amortized operation cost; it is not an isolated instruction
latency or a CPU-cycle count. Its later latency pass samples one operation in
sixteen from a separate execution window. The clock overhead is included.
Those latency quantiles and throughput means are consequently observations
from different windows, not statistics of one shared sample set.

The concurrent reader row sums operations across all reader threads and uses
the longest reader wall time. Its `ops_per_s` is aggregate throughput. Its
`ns_per_op` is **the inverse of aggregate throughput**, not the mean latency
of one call. With three readers this value can be approximately one third of
an individual reader's amortized time. A report should use aggregate reads/s
for these rows and the separately sampled quantiles for latency. Calling the
aggregate inverse a two-nanosecond individual read would be incorrect.

Concurrent readers sample one in 1,024 operations. Their samples are pooled
across reader threads within a run, then per-run quantiles are calculated.
The summary takes the median of the three per-run quantiles. These are
**medians of quantiles**, not quantiles of all three runs pooled together.
The rank rule is floor((n-1)*p). Concurrent writer rows do not record latency
samples; their zero `p95/p99/p999` values mean **not measured**, not zero latency.

The smallest nonempty sample set in the corrected campaign is 1,663. Native
publication has 1,954 samples per run; sequential full-size passes have 7,813.
P99.9 can therefore depend on only roughly two to eight observations near the
top of a run. These short runs cannot establish a reliable rare-tail bound.
Sample counts and min/max run quantiles should accompany any P99.9 discussion.
No service-arrival queue is modeled, so these are completed-call timings rather
than an open-loop service latency distribution.

## Fairness and scope of the comparisons

The point comparisons preserve copied 16-bit point semantics. Direct AtomicU16
and equal-storage-width AtomicU64 controls are present, so Local Seal is not
compared only with unnecessarily heavy transactions. The hot point is the
last visible row, a leaf; the optimized tree reader uses its justified
single-word specialization. That is an explicitly favorable point shape,
not a guarantee for all internal rows. The full-cycle deterministic stride
uses 104729, coprime to all three selected array sizes; it is a reproducible
coverage pattern, not a random-key or adversarial-key distribution.

Fixed-group reads return one whole-group snapshot. The K=4 packed AtomicU64
baseline is essential because its complete logical state fits in one machine
word. K=7 and K=24 sequence-counter and mutex baselines preserve the requested
snapshot semantics. The sequence baseline uses atomic payload, with its
ordering proof in `BASELINE_REVIEW.md`; it is not a racy non-atomic seqlock.
The nonuniform assignment generator now mixes member and request indices and
is described as a mixed request, not an independence or entropy claim.

The tests exercise correctness separately; timed loops mostly reduce returned
values to a checksum rather than running a full linearizability oracle. Timing
success does not add a new correctness theorem. A stalled odd sequence-counter
writer and a stalled Local Seal writer also have different reader-progress
behavior; a throughput ranking does not capture that distinction.

Native acquisition variants include borrowed and owned guards. A borrowed
RwLock guard blocks writers while held, whereas immutable snapshot guards can
retain old objects. Their acquisition costs alone should not be represented as
identical progress or retention guarantees. The two native-group owned-guard
paths both acquire seven Arc-owned objects and are a more focused comparison
of the additional registry/seal work. Allocations and destruction are charged
on the corresponding publish path. The campaign has no complete state-store,
TTL, recovery or application throughput workload.

Modes are shuffled deterministically between repeats, but variants within a
mode remain in a fixed order. Three repeats reduce some noise without removing
order bias, host scheduling, frequency effects or a fixed periodic access
pattern's interaction with periodic sampling. Single-thread warmup is 4,096
operations, while concurrent windows start together at a barrier without a
separate warmup window. Those distinctions must remain visible in the scope.

## The cache-line experiment is a useful conditional result

Both epsilon choices use the same explicit-parameter API, the same 24-member
layout and the same alternating logical target/zero requests. Neither is
charged an online mode search. This isolates two valid representations of the
same request: epsilon 1 installs 15 words in three 64-byte address units;
epsilon 2 installs 11 words in four. The algebra and actual-address test
establish that support difference. Cache-line occupancy is not hardware
atomicity, and address support is not a counter of ownership transfers.

The hot-row reader uses only members 0..7 plus the shared group word. The
snapshot reader uses the complete group. These are distinct declared queries
and should not be blended into one winner. Every group seal is still shared
by all readers in both policies.

The saturated test lets each policy write as quickly as it can. Reader rates
therefore experience different write rates. Both rates must be reported
together; a reader-only ranking is not a matched-load comparison.

The paced test targets 200,000 writes/s, but it did not achieve an identical
rate in all runs:

| Query | Epsilon | Writer rate median /s | Minimum /s | Maximum /s |
|---|---:|---:|---:|---:|
| Hot rows | 1 | 200,007.577 | 199,928.094 | 200,007.705 |
| Hot rows | 2 | 193,577.268 | 191,814.453 | 200,007.635 |
| Snapshot | 1 | 198,333.560 | 196,222.247 | 200,007.733 |
| Snapshot | 2 | 196,238.910 | 194,132.619 | 200,007.680 |

It must be described as **target 200k with observed achieved rates**, not an
exact matched-200k experiment. Its pacing is a writer busy wait against an
absolute deadline; after a scheduling delay it can issue catch-up bursts.
Average achieved rate does not characterize that burst shape. These details
limit a causal attribution of tail changes solely to coherence traffic.

The observed saturated hot-row median aggregate reader rates are 338.0 M/s
for epsilon 1 and 215.4 M/s for epsilon 2, with writer medians 2.986 M/s and
2.687 M/s respectively. This supports further testing of the line-support
hypothesis on this declared workload; it does not establish that fewer written
lines always win. For whole snapshots, saturated median sampled P99.9 is
6,934 ns for epsilon 1 and 5,648 ns for epsilon 2. There is no universal tail
dominance even in these exploratory results.

## Noise and hardware interpretation

The host reports a Xeon Platinum 8573C and nine exposed virtual CPUs, with a
hypervisor flag. Affinity pins virtual CPU IDs; physical-core topology and
exclusive physical-core use were not verified. CPU quota files were not
exposed. `perf_event_open` for self-only cycles returned permission denied.
No PMU counts of coherence, cache misses, instructions or memory-controller
traffic were collected. NUMA behavior is not established by these runs.

Several short microbench cases have large cross-run spread: `store_relaxed`
has max/min amortized time about 8.6x, and the 127-row hot AtomicU16 read about
8.5x. Such variation precludes interpreting small median differences as stable
performance gains. Min/max results have been preserved and should be used.
For example, native 4,096-byte plain-registry group publication has per-run
P99.9 ranging from 3,371 ns to 186,759 ns, with a 19,454 ns median. The experiment
does not identify whether such outliers come from allocator behavior, host
scheduling or another cause; it must not label an unmeasured cause as fact.

The tested encoded point arrays reach 65,535 words, and the dependent-load
probe reaches 262,144 words. Those are limited footprints; they do not show
performance under a full engine's large working set, long-lived pinned native
values or sustained memory pressure. Separate adversarial tests address finite
correctness scenarios, not steady-state production memory behavior.

## Accepted use in the research report

The report may use these results to identify promising or costly instructions,
reader paths, preparation work and physical support hypotheses. It should keep
the corrected source/binary identity, measured rates, run ranges and sample
limitations attached to those observations. The data do not justify a claim
that Local Seal has beaten direct atomics in their own scalar contract, that
line support directly measures coherence bytes, that nominal 200k is exact,
or that a complete native/durable concurrent state engine is already faster.

No additional timing run is required merely to obtain prettier medians.
A next experiment should address a concrete uncertainty: independently
controlled arrival and completed write rates, fixed writer pauses, dedicated
physical cores with PMU access, or a different working-set and native-lifetime
regime. Main merge remains outside this review's authorization and verdict.
