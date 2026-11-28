# Independent final review: matrix 2

Evidence: [120 aggregate runs](results/matrix-2/runs.csv) and
[environment/source manifest](results/matrix-2/environment.json), recorded at
research commit `087b3227e839d79943a42fedcbf7c4706c5dc147`. All four recorded
source hashes match that commit. The matrix has 40 groups with exactly three
repetitions: five backends, four scenarios, one/eight workers, 200 ms warmup and
2-second measurement. This review calculated the retained CSV and inspected the
controls; it ran no new hardware benchmark.

## Decision: sufficient evidence for a scoped phase conclusion

**Reject the packed or split protocol as a universal replacement for locks.**
The workload-specialized one-lock-per-pair controls reverse the write conclusion:
they are substantially faster than both atomic protocols in hot all-write and
disjoint all-write. The load-only read advantage survives those stronger controls.
The 95%-read result remains positive for aggregate throughput, but the advantage
is much smaller and comes with CPU, fairness and writer-tail tradeoffs.

These outcomes directly answer the remaining questions from matrix 1. Further
broad repetitions are not necessary to decide this phase. The next substantive
research work is the separately tracked ownership/lifetime and durable-publication
problems, not selecting more favorable runs of this scalar experiment.

## Fixed-pair controls are valid for this workload

All measured transactions address a fixed group `(2i,2i+1)`. A single
`RwLock<[u32;2]>` or `Mutex<[u32;2]>` protects exactly that operation's complete
state. The controls preserve atomic pair results, staged checked increments and
the same final-count validation. They intentionally do not implement arbitrary
overlapping index transactions, which this workload never invokes.

The controls use 128 bytes per pair, matching two 64-byte cells and the same
262,144-byte declared array footprint. Their active lock/data locations are still
different, so the experiment measures a competent grouping choice, not a pure
instruction-for-instruction substitution of one lock primitive. This is the
appropriate comparison for the declared access pattern.

## Eight-worker throughput

Units are millions of checked operations per second. Each cell contains the
median and `[minimum, maximum]` across three runs.

| Scenario | Packed SC | Split SC | Per-cell RWLock | Pair RWLock | Pair Mutex |
|---|---:|---:|---:|---:|---:|
| Hot read | 654.132 [602.419,714.377] | 559.019 [529.973,584.708] | 3.178 [2.827,3.750] | 9.322 [9.234,9.510] | 9.588 [9.282,9.647] |
| Hot, 95% read | 19.180 [17.353,19.407] | 12.046 [11.946,12.233] | 0.268 [0.231,0.473] | 7.329 [6.890,7.651] | 9.448 [9.290,10.729] |
| Hot, all write | 2.084 [1.957,2.116] | 1.922 [1.799,2.338] | 0.411 [0.261,1.238] | 9.152 [8.265,12.594] | 8.627 [8.017,12.557] |
| Disjoint, all write | 100.260 [99.836,102.887] | 70.585 [70.513,75.825] | 110.918 [108.277,111.799] | 190.823 [188.473,196.730] | 197.431 [150.086,209.901] |

Against the **highest median of the two pair-lock controls** in each row:

| Scenario | Packed/control | Split/control | Interpretation |
|---|---:|---:|---|
| Hot read | 68.23x | 58.31x | Strong restricted read-path result |
| Hot, 95% read | 2.03x | 1.27x | Aggregate throughput advantage with material tradeoffs |
| Hot, all write | 0.228x | 0.210x | Pair RWLock is 4.39x faster than packed and 4.76x faster than split |
| Disjoint, all write | 0.508x | 0.358x | Pair Mutex is 1.97x faster than packed and 2.80x faster than split |

The qualitative reversals do not depend on choosing favorable medians. The
fastest packed hot-write run, 2.116 Mops/s, is below the slowest pair RWLock and
pair Mutex runs, 8.265 and 8.017 Mops/s. For disjoint writes, packed's fastest
102.887 is below both pair controls' minima, 188.473 and 150.086. Conversely,
the slowest packed hot-read run is 62.44x the fastest pair Mutex run, and the
slowest split hot-read run is 54.94x it. These endpoint comparisons describe
the recorded samples; they are not confidence intervals.

The original two-lock control still has a large disadvantage in hot writes;
within this matrix packed is 5.07x its median. That does not rescue a generic
write claim when a simpler control for the actual footprint is faster than
packed. Do not combine matrix 1's 33.76x ratio with matrix 2's grouped controls
as if both matrices were one simultaneous experiment.

## Expanded stamps have a measurable but workload-dependent cost

The split representation keeps a separate atomic payload and 63-bit stamp,
instead of sharing 64 bits between payload, lock and a 31-bit generation. Both
remain fixed `u32` objects with no generic borrowing or reclamation.

At eight workers, split/packed median throughput is:

- **0.855** for hot read;
- **0.628** for hot 95%-read;
- **0.922** for hot all-write, with overlapping run ranges;
- **0.704** for disjoint all-write.

This prices the tested representation tradeoff; it does not establish a universal
latency surcharge for a stamp load/store. The one-worker read medians run in the
opposite direction: split 169.818 versus packed 127.623 Mops/s for hot read,
with overlapping, variable ranges. Both one-worker write cases clearly favor
the pair controls: hot-write medians are 25.688 packed, 19.806 split, 41.795 pair
RWLock and 44.999 pair Mutex. No hardware-counter evidence isolates exactly how
much of a difference comes from an instruction, cache state, scheduling or code
generation.

## CPU and fairness tradeoffs remain

The following CPU occupancy is the median of each run's
`(process_user_s + process_system_s) / process_wall_s`. These are whole-process
quantities including warmup, validation and sorting, not CPU of only the timed
interval. Fairness is the median per-run `max_worker_ops / min_worker_ops`.

| Eight-worker scenario | Packed CPU / imbalance | Split CPU / imbalance | Pair RWLock CPU / imbalance | Pair Mutex CPU / imbalance |
|---|---:|---:|---:|---:|
| Hot read | 6.35 / 1.82 | 6.12 / 2.33 | 6.30 / 3.15 | 4.59 / 1.86 |
| Hot, 95% read | 6.05 / 3.98 | 6.02 / 3.53 | 4.64 / 4.01 | 4.48 / 2.09 |
| Hot, all write | 5.79 / 5.47 | 5.94 / 13.25 | 4.54 / 2.23 | 4.72 / 1.60 |
| Disjoint, all write | 6.29 / 2.84 | 6.23 / 3.36 | 6.17 / 2.78 | 6.18 / 2.27 |

Packed's 2.03x hot-95%-read throughput advantage over pair Mutex accompanies
about 6.05 versus 4.48 average CPU occupancy and worse observed worker imbalance.
Split's 1.27x throughput advantage likewise consumes about 6.02 versus 4.48.
This is not a low-CPU or fair-service result.

For hot all-write, split has a run with **48,640** operations on its slowest
worker and **1,317,376** on its fastest: **27.08x** imbalance. Its median is
13.25x. Packed ranges from 5.02x to 6.20x; pair Mutex's median is 1.60x.
Min/max data does not prove starvation or its absence, and unequal worker
progress also occurs in disjoint workloads. Without per-worker CPU accounting
and fixed placement, do not attribute every imbalance to the algorithm alone.

The same guest reports lower occupied CPU capacity in this matrix than in many
matrix-1 cases despite the same eight-CPU affinity set. There is still no
individual worker pinning, quota information or PMU record. Within-matrix
comparisons and explicit ranges are the appropriate evidence; cross-matrix
differences are not a hardware-cause investigation.

## Write latency does not uniformly improve

Eight-worker hot 95%-read write samples, in repetition order:

| Backend | Write sample counts | Sampled write p99, microseconds |
|---|---|---|
| Packed SC | 1,928 / 1,904 / 1,639 | 6.152 / 5.546 / 63.255 |
| Split SC | 1,176 / 1,223 / 1,141 | 57.505 / 90.936 / 76.040 |
| Pair RWLock | 742 / 677 / 693 | 7.139 / 82.712 / 36.880 |
| Pair Mutex | 1,051 / 946 / 881 | 19.462 / 38.428 / 42.940 |

Packed's good two runs do not establish a consistently better writer tail;
its third sampled p99 rises to 63.255 microseconds. Split's write-p99 range is
above pair Mutex's in these runs despite its higher overall throughput. Pair
RWLock is also variable. At most a few dozen samples determine each reported
upper percentile here, and sampling is periodic/closed-loop.

The per-cell RWLock still has only 26/27/48 write samples for hot95; all three
write p99 values are maxima. Two seconds did not solve that precision problem.
Across matrix 2, five runs have fewer than 1,000 total samples and ten
write-bearing runs have fewer than 1,000 write samples.

For hot all-write, sample sizes are materially larger for the competent
controls. Packed write p99 spans 42.224–64.925 microseconds; split spans
42.728–62.879; pair RWLock spans 21.055–32.691; pair Mutex spans 12.415–30.725.
These observations favor the paired controls in this workload, although they
remain sampled saturation diagnostics rather than independently paced service
latency. Sampled maxima include 8.872 ms for packed hot-write and 11.902 ms for
pair RWLock hot-write; a fast p99 is not an absence-of-pauses guarantee.

## Correctness and claim scope

The new split protocol received a separate SC proof review and native tests.
After hardware measurements ended, the added finite Loom models checked its
stamp-all / payload-all / stamp-all reader and fully reserved writer: 715
executions for overlapping writers with `b=a+c`, and 17 for prepublication
abort, at preemption bound 2, with neither reaching the 50,000 permutation
parameter. See [model scope and exact commands](models/README.md). This bounded
evidence supplements the SC argument; it neither validates AR nor solves
generic lifetime or persistence.

The results justify investigating load-only scalar reads, transaction footprint
grouping and the cost of wider generations. They also give direct evidence to
reject a universal-lock-replacement claim. They do **not** establish:

- an original concurrency algorithm;
- end-to-end improvement of `Store<K,V>` with its complete contract;
- superiority over Valkey, Kevy, Papaya or scc at equivalent functionality;
- arbitrary native zero-copy reads, owned removal during outstanding borrows,
  TTL, bounded reclamation or durable atomic commit;
- improved energy use, fairness, worst-case latency or long-running stability.

No storage-memory advantage can be inferred from process RSS. All lock controls
report 17,024 KiB, while the fastest sampled read runs of the two atomic kernels
reach 29,556–37,932 KiB. Their large sample vectors and post-run sorting are part
of that process peak; the declared cell arrays are equally sized.

The final conclusion should retain the positive read finding and the negative
write finding together. The follow-up changed the decision because it tested
the actual remaining comparator weakness, which is the purpose of this stage.
