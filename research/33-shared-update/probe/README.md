# Shared writer diagnostic

This Linux x86-64 harness compares ordinary Nazo update calls on exactly four live, no-expiry i64 values with fixed physical shard IDs 17, 85, 150 and 229. Setup emits the actual key, routed lock address and resident value address. It verifies distinct 64-byte-aligned line numbers for the four resident values. Each process reuses one RandomState, four keys and table across twelve cells. Each worker either keeps its key or follows 0,1,2,3 repeatedly. There is no per-step synchronization. All four terminal values and returned-value sums are checked after every cell.

Mode 0 has no per-call clocks. Mode 1 measures end-to-end native API time once at one pseudorandom position per 64 calls per worker. Mode 2 substitutes the sampled-only copied mutate path, timestamps before acquisition and just after acquisition, and tries immediate admission before the normal write fallback. Other calls remain ordinary. This probe has additional instructions and an in-lock timestamp. A failed try is an observed nonzero raw lock state; a successful try still requires the cache coherence protocol. Timing categories include the sampling clock costs. Each trial supplies 16,384 sampled observations, with 17 observations in its top 0.1% set. All three partitions and the miss flag for every sample are archived in little-endian records of 25 bytes each.

Throughput uses all completions / single makespan. CPU/op uses CLOCK_PROCESS_CPUTIME_ID over the whole batch. RSS/PSS is ready-state smaps_rollup with the current mode's buffers allocated. Worker CPU and voluntary/involuntary scheduler switches use Linux RUSAGE_THREAD across each timed loop. Worker wall spans exclude initial scheduling delay before that worker leaves the start barrier. Its CPU/wall fraction is not the fraction of total makespan spent waiting for a lock. One guest CPU eliminates simultaneous execution by different guest CPUs; worker preemption and interleaving still occur.

## Reproduce

Run from the repository root with rustup, Rust 1.100.0 and guest CPUs 0,2,3,4,5 available. For another machine, choose CPUs allowed by its process affinity and record them. The build script creates its destination and requires a fresh directory. The probe uses the baseline Cargo.lock and release profile. It adds methods only to its disposable source copy. Four-CPU trials alternate direction and rotate ordering; the three single-CPU replicates are a separate topology intervention with independent process hash seeds. Sampling masks and round order are deterministic.

```sh
D=research/33-shared-update/probe
python3 "$D/build.py" . /tmp/r33-probe-build
B=/tmp/r33-probe-build/target/release/examples/r33
taskset -c 0 python3 "$D/run.py" "$B" /tmp/r33-samples-four --cpus 2,3,4,5 --reps 6 --lane-ops 262144
taskset -c 0 python3 "$D/run.py" "$B" /tmp/r33-samples-one --cpus 2,2,2,2 --reps 3 --lane-ops 262144
python3 "$D/analyze.py" /tmp/r33-samples-four
python3 "$D/analyze.py" /tmp/r33-samples-one
```

## Recompute from recorded samples

```sh
D=research/33-shared-update/probe
python3 "$D/analyze.py" "$D/four-vcpu"
python3 "$D/analyze.py" "$D/one-vcpu"
```

The two directories contain per-trial throughput, CPU, RSS/PSS, tail quantiles, raw process intervals, routes, per-repetition lossless samples and guest snapshots. The packer validates each decompressed member against the direct output. For the run reported here, the probe ELF SHA-256 is 11f70666a2d5bfea920aca1ba4d8875d60f2ffa2c794aceeff56be8fc67d03e9. Absolute paths, linker build identity and debug information can change that digest on another installation.
