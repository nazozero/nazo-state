# External-lock and immutable-snapshot experiment

`contention.rs` adds one explicitly separate semantic experiment. It does not
change the frozen sequential benchmark programs or the map implementations.

## Equal wrappers and operations

The three structures are `WordMap<true>`, `WordMap<false>`, and hashbrown with
boxed native values. Every structure uses the same `DefaultHasher` and a native
32-byte value that does not implement Clone. Replacement in the hashbrown
control changes the value inside its existing Box; it does not add an unrelated
allocation to the write path.

The `rwlock_mixed` mode puts exactly one identical `parking_lot::RwLock` around
each structure. A read holds a read guard while accessing the native value. An
increment obtains the write guard, reads the current value, and inserts its
incremented replacement before releasing that guard. Thus the entire
read/modify/write is atomic under this adapter. Uniform keys and a single-hot-key
case use identical operation traces for all three structures.

For each worker there are exactly `floor(ops_per_thread / 10)` increments, with
the other operations being reads. These operations are shuffled independently
for each worker before timing. Consequently 131,072 operations per worker means
13,107 writes per worker; the precise read/write count is recorded. Total work
is `threads × ops_per_thread`, not a constant total as thread count increases.
The default thread counts are 1, 4 and 8, and the default resident cardinality is
16,384 keys. The single-hot-key case retains that same resident set but directs
every operation at one key.

The `immutable_arc` mode shares an immutable `Arc<Map>` and performs only reads,
with no lock acquisition or per-operation Arc clone. It measures a stable
snapshot. It permits no concurrent mutation and establishes no concurrent
publication/reclamation algorithm. Its timings must not be presented as an
implementation of the mixed mode's update semantics.

After every timed run, verification checks every exact key, its native id and
its expected counter, as well as cardinality and total increments. Immutable
reads also require an exact aggregate checksum. Mixed-mode read checksums may
differ across runs because reads can observe different valid interleavings;
their final counters must still match the same independently accumulated
expected increments.

## Timing and thread CPU evidence

Thread creation, map construction and trace generation are outside timing.
Workers rendezvous before the timed start barrier. Wall time then includes the
start-barrier release, the operation loops, final optional CPU-stat reads and
one completion message per worker. Joins and final exact-state verification
occur afterwards. Output is whole-run wall ns/op and aggregate throughput.
There are no single-operation latency percentile claims.

The optional CPU evidence reads the executing worker's own
`/proc/thread-self/stat` user+system tick counters. `getconf CLK_TCK` supplies the
tick scale once before measurements. If either interface fails, CPU fields are
absent. These are **coarse per-thread CPU ticks**, not PMU cycles or high-resolution
thread CPU clocks. With CLK_TCK=100 the quantization is 10 ms per worker; a zero
delta in a short case does not mean the worker consumed no CPU. The sum must
not be used to claim small CPU-efficiency differences below that resolution.

Default `--sample-every 0` avoids clocks around individual lock acquisitions.
A separate diagnostic run can use `--sample-every 1024`. Only selected
operations then time the wait until lock acquisition and the interval inside
the guard up to immediately before release; unlock itself is outside the
sampled hold interval. Counter bookkeeping is performed after releasing the
guard. These samples include the measurement's own clock overhead. They
are labelled aggregate sampled wait/hold nanoseconds and sample counts, not
unperturbed lock costs or per-request P99. Read-only Arc mode has no lock samples.
Do not pool sampled and unsampled throughput results.

## Execution and scope

Run this binary with the process allowed to use multiple guest CPUs. **Do not
launch it through the single-CPU `run_pinned.py` helper**, because child threads
would inherit that one-CPU affinity. The binary prints its effective
`Cpus_allowed_list` before measurement. It does not claim that guest CPUs are
isolated physical cores or that scheduler migration/host contention is absent.

After source freezing and while other benchmarks are idle:

```
prototype/target/release/contention \
  --threads 1,4,8 --ops-per-thread 131072 --keys 16384 --rounds 3
```

Optional separately labelled lock diagnostics:

```
prototype/target/release/contention \
  --threads 1,4,8 --ops-per-thread 131072 --keys 16384 --rounds 3 \
  --sample-every 1024
```

The global external lock deliberately holds the concurrency mechanism fixed.
This experiment studies how directory lookup/update work interacts with its
hold time and contention. It does not supply declared-footprint isolation,
multiple-key atomic commits, lock-free progress, durable publication, or an
original concurrency protocol. No comparison against sharded Nazo-State is
used to attribute a wrapper-level result to a new core algorithm.
