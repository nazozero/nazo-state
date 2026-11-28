# Independent review of matrix 1

Inputs: `concurrency-matrix-1/runs.csv` and `environment.json`, 216 run rows,
72 backend/scenario/thread groups, exactly three repetitions per group. This
review performed CSV calculations and source reads only; it launched no benchmark.

The recorded research revision is
`76764af88a0266097c6f69be996580025c3b6fdf`. All three source hashes in the manifest
match that revision. In particular, the measured `measure.rs` hash is
`d9a5dfcf6f1bcfcc7485612811e2b345ccd0eb482b0983e64838650e51163217`.
Later working-tree edits must not be treated as the source of these results.

## Decision

The data supports a strong **restricted read-path screening result**, but the
largest contention ratios are not a stable general concurrency advantage.
Retain every run and its spread. Before treating the fixed-pair write result as
a meaningful algorithm comparison, add a competent one-lock-per-pair control.
The existing per-cell control remains useful for the finer-grained object; it
does not establish the best implementation of the actual fixed-pair workload.

There is substantial run-to-run variation even for immutable hot reads, and
the contended write cases exchange much higher CPU occupancy for throughput.
Worker imbalance and thin write-latency samples prohibit claims of fair service,
stable writer tails or low resource use. No PMU data was collected, so cache-line
migration, futex frequency, scheduling and topology effects must not be presented
as measured root causes.

## Throughput and variability

Below, throughput is millions of checked operations per second. Brackets are
the minimum and maximum of the three recorded runs; ratios divide the two
medians. These are descriptive statistics, not confidence intervals.

| Eight-worker scenario | Packed SC median [min, max] | Per-cell RWLock median [min, max] | Median ratio |
|---|---:|---:|---:|
| Point hot read | 720.822 [690.911, 1137.188] | 9.131 [8.529, 13.235] | 78.95 |
| Pair hot read | 793.457 [393.358, 847.003] | 3.535 [3.427, 4.002] | 224.44 |
| Pair uniform read | 652.718 [216.131, 666.021] | 38.310 [33.709, 39.238] | 17.04 |
| Pair hot, 95% read | 19.197 [18.970, 35.852] | 0.223 [0.122, 0.329] | 85.90 |
| Pair hot, 50% read | 3.808 [2.552, 5.239] | 0.309 [0.050, 2.985] | 12.34 |
| Pair hot, all write | 2.924 [2.454, 3.001] | 0.087 [0.086, 0.175] | 33.76 |
| Pair disjoint, 95% read | 340.170 [339.456, 646.445] | 86.732 [80.303, 121.071] | 3.92 |
| Pair disjoint, all write | 113.025 [104.091, 116.884] | 96.501 [69.209, 116.573] | 1.17 |

The immutable hot-pair read advantage remains large even when comparing the
slowest packed run with the fastest RWLock run: 98.29x. That is useful evidence
for this load-only scalar path. It is not a whole-engine result and is not a
comparison with the best fixed-pair representation.

By contrast, the hot 50%-read RWLock runs differ by **59.20x**. The slowest packed
run divided by the fastest RWLock run is **0.855**, while the opposite endpoints
give 103.90. A single 12.34x median headline conceals that uncertainty. The
disjoint-write ranges overlap: the corresponding endpoint ratio spans
**0.893 to 1.689**. The 1.17x median is insufficient for a reliable universal
write-path improvement. At one worker in hot all-write, packed SC is actually
26.902 Mops/s versus RWLock's 27.888 Mops/s (median ratio 0.965).

Immutable inputs remove update conflicts as an explanation for all variability:
one-worker packed hot-pair reads vary from 28.862 to 117.298 Mops/s, and eight-
worker uniform reads vary by 3.08x. The runs have process affinity to eight
guest CPUs, no individual worker pinning, no accessible quota file and no
guarantee of exclusive physical-core ownership. The data does not identify
which environmental or scheduling mechanism caused these changes.

## CPU occupancy and worker imbalance

CPU occupancy here means `(process_user_s + process_system_s) / process_wall_s`
computed for each run, then taking its median. It includes startup, the 200 ms
warmup, the timed phase, validation and sample sorting. It must not be relabeled
as timed-interval CPU or precise CPU cost per operation.

| Eight-worker scenario | SC median CPU occupancy | RWLock median CPU occupancy | SC median max/min worker operations | RWLock median max/min |
|---|---:|---:|---:|---:|
| Pair hot read | 7.58 | 7.84 | 1.24 | 1.37 |
| Pair hot, 95% read | 7.76 | 1.08 | 1.67 | 1.94 |
| Pair hot, 50% read | 7.65 | 1.03 | 12.58 | 3.83 |
| Pair hot, all write | 7.73 | 1.14 | 7.26 | 3.34 |
| Pair disjoint, all write | 7.83 | 7.80 | 1.16 | 3.29 |

Hot all-write consumes a median **7.516 CPU seconds** for packed SC versus
**1.126 CPU seconds** for RWLock over roughly one-second processes. The RWLock
median system-time fraction is 86.1%; SC's is 5.2%. The source uses spin/yield
on the packed path and permits parking on the lock path. The resource record
therefore establishes a materially different execution regime. It does not
measure lock-convoy length, context switches or cache coherence directly.

Packed hot all-write workers differ by 4.60x–12.13x across repetitions. In the
50%-read case, one run ranges from **52,992** operations on the slowest worker
to **963,840** on the fastest, an 18.19x ratio. Every worker progressing in a
short run does not establish starvation freedom; aggregate throughput cannot
stand in for service fairness. Only minima/maxima were retained, so a Jain
fairness index or per-worker distribution cannot be reconstructed.

One particularly informative irregularity is packed hot 95%-read repetition 2:
35.852 Mops/s with 3.798 whole-process CPU seconds, versus 18.970 Mops/s with
7.570 CPU seconds in repetition 1. Lower CPU consumption coinciding with higher
throughput is compatible with a different contention/scheduling regime, but is
not evidence for one specific hardware cause. Do not discard this repetition.

## Sampled tails are not uniformly estimable

The timer samples one operation out of every 1,024, after operation selection.
Read/write samples are separated correctly, and the output names the maximum
as sampled. However, short slow runs often cannot support tail comparisons:

- Eight-worker RWLock hot 95%-read has only **11, 14 and 4 write samples**.
  Its reported write p99 values of **475.152, 294.146 and 176.794 microseconds**
  are each exactly that run's maximum sampled write, by nearest-rank arithmetic.
  They are not stable estimates of the population's 99th percentile.
- Packed SC in the same scenario has **714, 718 and 1,290** write samples, with
  p99 **6.764, 8.419 and 2.210 microseconds**. Precision is unequal between the
  two backends; a ratio of the displayed p99 values would overstate the evidence.
- RWLock hot all-write has **63, 62 and 128** samples. The first two p99 values
  are their maxima and the third is its second-largest observation. Packed SC
  has **1,800, 2,198 and 2,145** samples, with write p99 **25.806, 17.912 and
  31.203 microseconds**. These also need ranges and a sample-count qualifier.
- Across the matrix, **32/216** runs have fewer than 1,000 total samples, making
  their p99.9 the sampled maximum. Of the 135 runs with writes, **18** have fewer
  than 100 write samples and **49** have fewer than 1,000.
- Fast pooled percentiles do not eliminate large observed pauses. Packed hot
  95%-read repetition 2 has a **32.757 ms sampled maximum**; its write p99 is
  still only 2.210 microseconds. The maximum's operation class is not retained
  in the aggregate, so it cannot be assigned to a writer.

The appropriate immediate report is “sampled closed-loop diagnostics,” with
per-run counts. Suppress substantive p99/p99.9 comparisons for thin samples.
If writer tails become a decision criterion, use a focused class-stratified
sampling experiment or a dedicated writer workload; merely extending 750 ms
to 2 seconds will not make 4–14 write samples adequate. A changed sampler must
be applied to every compared backend and recorded as a new experiment.

The largest measured interval is 784.008 ms, 4.53% above nominal, in contextual
Store hot 50%-read. The harness uses actual last-completion elapsed, so this
overshoot is charged rather than hidden. It cannot explain the order-of-
magnitude throughput gaps.

## Why pair controls are necessary

Every measured mutation addresses the immutable pair `(2i, 2i+1)`; no transaction
crosses those groups. A single `RwLock<[u32; 2]>` or `Mutex<[u32; 2]>` therefore
implements the measured pair contract directly, including once-only callback
execution and publication after staging. It removes a second lock acquisition
and the possibility of waiting on a second lock while retaining the first.

This is a justified workload-specialized control, not an invalid weakening of
the measured operations. The two-lock control remains useful for the more
general arbitrary-cell API, but its capability is not exercised by this matrix.
Compare both group granularities and label their different physical layouts;
packing two values into one group is itself a representation decision.

The pair RWLock tests whether shared read admission still dominates after
grouping. The pair Mutex is the competent simple write-heavy alternative.
Neither result should be predicted from the 2-lock timings. A split-stamp SC
control is separately useful to test how much the packed representation saves;
it still holds atomic scalars and proves nothing about arbitrary native values
or reclamation. Its protocol needs its own safety argument before measurement.

## Targeted follow-up, without repeating the broad matrix

Approve the proposed **four** scenarios:

1. `pair-hot-read`: read admission cost after competent grouping.
2. `pair-hot-95r`: interaction of mostly readers with occasional writers.
3. `pair-hot-write`: directly resolves the large two-lock/parking comparison.
4. `pair-disjoint-write`: isolates uncontended writer/stamp overhead and tests
   the currently overlapping write-throughput ranges.

Use 1 and 8 workers, three repetitions, the five relevant controls in one
shuffled follow-up, and 2-second timed intervals. Omitting hot all-write would
leave the exact 33.76x contention question unanswered. Point hot read is already
the clean scalar control and need not be repeated. Do not include full Store in
this focused matrix; its hashing, exclusive all-Keep transactions and randomized
shard placement answer a different question.

Retain spread, CPU occupancy, worker extrema and operation-specific sample counts
again. Full per-worker counts would cost only a small post-run row if a fairness
index is needed. Do not repeat indefinitely to select a favorable stable subset;
if dispersion remains large, conclude that this host/screen cannot resolve the
small crossover. No new universal speedup or resource claim follows from a
second matrix alone.

## Memory interpretation

All 72 RWLock and 72 Store processes report exactly 16,512 KiB peak RSS. Packed
SC has that same value in 69 runs and 17,796/19,816/22,552 KiB in three runs.
These are process high-water marks, not the cell-array footprint. The sampler
stores and sorts more samples in faster runs, and thread/runtime/allocator costs
are also included. The observations cannot establish a storage-memory advantage;
the matched padded arrays have the same declared 262,144-byte layout by design.
