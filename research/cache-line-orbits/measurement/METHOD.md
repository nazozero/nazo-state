# Measurement contract

## Environment and interpretation

Run `python3 measurement/probe_environment.py > results/environment.json` before
the experiment. On this run the virtual machine exposes Intel Xeon Platinum
8573C, nine guest CPUs, 64-byte lines, 48 KiB L1 data cache, 2 MiB L2 and 260 MiB
L3 through CPUID. These are visible labels, not an assertion that a process owns
those caches. `sched_setaffinity` succeeds for a guest CPU, but neither a
dedicated physical core nor physical NUMA placement is established. Hardware
`perf_event_open` probes fail with ENOENT; cycles, retired instructions, cache
misses and branch misses are therefore **not measured** here.

Pin the process using the supplied launcher. Run timed cases serially while the
other research processes are idle. Record the source commit, Rust version,
command, flags, workload parameters and compact raw per-round observations.
The default optimizer should be the same for every structure. Inspect generated
assembly for actual vectorization; a source-level SIMD opportunity is not a
measured vector instruction count. Native-code flags must be stated explicitly.

Wall-clock results from this guest are exploratory. Interleaving structure order
and repeating the workload reduce drift but cannot establish a hardware-wide
performance advantage. The CPUID cache boundaries guide the size sweep; the
experiment must report live memory bytes and not infer hit levels from entry
count alone. A nominally large map with a small repeatedly queried subset does
not constitute a DRAM working set.

## Semantic groups

| Group | Operations | Comparison contract |
| --- | --- | --- |
| Sequential exact-key directory | Find, replace, delete/reinsert, grow | Same keys, same hash builder, exact equality, same value ownership and return checks |
| Address-stable native objects | Borrowed reads; growth/moving directory must preserve surviving object addresses | Candidate stable objects versus hashbrown with boxed native values; do not compare a boxed candidate solely to inline relocation |
| Nazo-State capability baseline | Public `Store::read`, `insert`, `remove`, `update` | Same hasher and key trace, separately labelled; Store also pays lock, TTL and atomic callback semantics |
| Static cell decoding | A fixed valid cell and logical query | Inherited decoder, rebuilt decoder and explicit-origin control have identical cell contents/logical outputs |

Do not call a plain sequential candidate a faster concurrent Store. Adding an
identical external `RwLock` to both structures can isolate sequential directory
cost under that wrapper, but it does not prove native multi-key transactions or
the declared-footprint isolation of Nazo-State.

The primary exact-key map baseline is hashbrown 0.17.2 (SwissTable), locked by
Cargo.lock. Native values are deliberately non-Clone. Addresses are checked
before and after growth and unrelated churn; replacement/removal ends the
previous object's lifetime and is not required to preserve its address.
Allocation and destructor work belong inside timed mutation intervals.

## Trace design

Use a reproducible seed and identical operation streams for each structure.
Include all of the following, with missing combinations listed rather than
implied to have run:

- Uniform successful lookups across the full logical set.
- Uniform negative lookups outside that set.
- A declared hot fraction and hot probability; never describe it as uniform.
- Dependent lookups where the previous value determines the next key, and
  independent lookups where queries are precomputed. Report them separately.
- Variable-length keys, including a long shared prefix. Charge hashing and
  exact equality. A prehashed result must have a paired prehashed baseline.
- Repeated updates of existing values; distinguish in-place change from
  replacement and record any change in allocation policy.
- Delete/reinsert cycles with constant live cardinality and both reused and
  new identities. Check that allocation/high-water capacity does not grow
  without a declared reason.
- Growth from small capacity. Report total growth cost and operation-level
  outliers separately from steady-state reads.

A full-space shuffled trace is preferred to a short randomly selected query
list for the large working-set experiment: repeated access to a small sample
can fit in cache even when the allocated table cannot. Key generation and trace
access overhead must be identical; a no-lookup control estimates their scale
but is not subtracted from measurements.

## Timing and raw evidence

Use a monotonic clock, `std::hint::black_box`, a checksum checked against an
independent expected value, and a warmup pass. Compile optimized code once.
Do not allocate a value or generate a key outside the timed interval for one
structure and inside it for another. Keep construction, steady-state reads,
mutation, growth and teardown as separate labelled phases.

Three or more order-rotated rounds are the initial policy. Record each round,
not only the best result. The median of round totals is a descriptive estimate,
not a confidence interval. A short pinned run may expose gross costs but cannot
substantiate production latency tails.

If operations are timed in batches, label all quantiles as **batch ns/op
quantiles** and record the batch size. They are not P95/P99/P99.9 of individual
requests. Measuring a clock around every sub-10-ns operation would itself be a
large perturbation. A separate individual-operation mutation/growth sample may
be useful when the operation is much larger than calibrated timer overhead;
it must remain a separately labelled measurement mode.

Compact raw evidence consists of one row per structure/scenario/size/round,
including operation count, elapsed ns, checksum, dimensions and batch summaries.
Retain a bounded raw batch sample only where it supports an observed anomaly.
Do not commit binaries or multi-megabyte regenerated traces. Workload generators
and seeds are the reproducibility source; hashes bind the executable/source.

## Physical cost accounting

Maintain a cost vector rather than an invented weighted scalar:

`(addressed lines, dependent load stages, bytes copied, object allocations,
freed objects, directory slack, retained bytes, lock domains touched)`.

Algorithmic line counts are counts of distinct addressed 64-byte regions under
the declared layout, **not measured cache misses**. Distinguish the cell/handle
directory from the native record/key allocation, including the first dependent
load to the native object. Account for source and destination lines, temporary
records and update plan search. Report read/write set overlap so that two moves
within one line are not charged like two unrelated DRAM transfers.

Virtual address distance does not determine CPU memory latency. Metric/line-set
theorems are representation models; any calibrated coefficients require real
measurements for the particular placement and machine. Object handles equalize
directory transfer sizes while moving the cost into indirect reads and native
allocation/fragmentation; that tradeoff belongs in both the proof and experiment.

## Line-load calibration

The `line_latency` binary constructs one random cycle over a contiguous vector
of exactly 64-byte aligned cells. Its dependent mode follows each cell's stored
successor. Its independent mode reads the same cell successors using an external
shuffled address vector; that vector occupies an additional eight bytes per
cell and is explicitly charged in output. Each timed mode traverses complete
cycles, so the large allocation is also the accessed working set. The source is
safe Rust and pays ordinary slice bounds checks. The measured ratio includes
their compiled cost as well as dependency and memory-system effects.

Suggested frozen-source command, after building release binaries:

```
python3 measurement/run_pinned.py -- prototype/target/release/line_latency \
  --bytes 4096,32768,1048576,16777216,536870912 --rounds 3 --loads 4194304
```

This calibrator measures wall-clock nanoseconds per load. It does not identify
which cache served a load, isolate a physical core or substitute for PMU data.

## Exact-word specialization

`word_bench` measures a separate `u64` specialization. Exact full-width keys are
generated by an invertible mixing permutation, and the miss set uses disjoint
preimages. `WordMap` stores the exact key information in its cell and owns only
`Box<Value>` off-cell; no second heap key copy is required. The same non-Clone
32-byte values are used by boxed hashbrown and the boxed BTreeMap control.
Inline hashbrown is a separate weaker-address-stability tier. BTreeMap provides
ordered-map semantics and does not pay hashing; it is an exact integer lookup
control, not a statement that it has the same representation or capabilities.

All hash-based structures use the same `DefaultHasher`. The benchmark covers
the full key set in the uniform and dependent streams, preserves separate hot
and absent streams, includes replacement and delete/reinsert allocation work,
and checks eight surviving native addresses across growth. The initial eight
growth inserts are outside the timed interval and the row is explicitly named
`grow_after_8`. No arbitrary-key, TTL, concurrent or durability guarantee is
inferred from this specialization's timing results.

CSV allocation fields report requested directory allocation bytes, auxiliary
allocation bytes, native allocation payload bytes and stored key buffers where
the API exposes them. They exclude allocator headers, allocator free lists and
other allocations not returned by those APIs. Unknown fields are empty rather
than zero. `cumulative_*` counters are source-level work accounting since the
particular map was constructed; they are not measured writes or instructions.
RSS and PSS are readings of the whole process, including workload traces and
memory retained by its allocator. They cannot be attributed solely to the
currently tested structure by subtracting results from different runs.
