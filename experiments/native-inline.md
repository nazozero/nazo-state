# Native fixed-size value layout experiment

The existing generic `Store` can store a fixed-size value directly. This
experiment compares `Store<[u8; 16], Vec<u8>>` with
`Store<[u8; 16], [u8; 64]>`, using the same 64 payload bytes, hash strength,
ordinary unprepared read API, locks, TTL-capable record and mutation machinery.
No production implementation was changed for the experiment.

This is a comparison of two caller-chosen native value layouts. `[u8; 64]` cannot
represent an arbitrary runtime payload length, so its results must remain
separate from the canonical variable-length byte API results. In the tested
fixed-64-byte workload both layouts retain ownership of all bytes and perform
the same logical overwrite. The array does not require a separate payload
allocation; the Vec does. Reads borrow the value and inspect its length and
first/last byte without copying it.

## Why this experiment was run

The [independent CPU profiles](../docs/results.md#cpu-profiles-and-stability)
identified allocator activity in the owned-Vec overwrite path. The profile was
recorded on a different CI host, so its percentages do not predict the local
speedup. It motivated a small A/B through the existing public API before adding
an allocator, pool, ownership wrapper or new concurrency algorithm.

## Method and reproduction

The source is [src/bin/native_inline.rs](src/bin/native_inline.rs). Its timing,
key/choice/sample streams and completion checks reuse the read-path harness,
while its `Store` comes from the **current production `src/store.rs`**, not the
older read-path baseline snapshot. The historical experiment used the production store at the measured revision identified in the results report.

Both layouts use:

- 65,536 prefilled `[u8; 16]` keys and 1,024 shards.
- One cloned, randomly keyed `RandomState` per round; no weaker hasher.
- Uniform keys, one/eight workers, and 100%/50%/0% reads.
- Three 500 ms measured rounds after 60 ms warm-up per case.
- Independently seeded key/operation/latency streams; worker offsets are not
  the SplitMix step. All streams reset after warm-up.
- Independent latency sampling with probability 1/64 and actual final worker
  completion as the elapsed-time endpoint.
- CPU time from the process, with the same sample/loop overhead in both layouts.
- Alternating adjacent layout order across rounds.

Every read-only row checks the checksum against its actual operation count.
The mixed/write rows call and complete the real public `Store::insert` operation;
the production correctness suite separately checks changing values, collisions,
transactions, expiry and native ownership. This test is about the fixed-size
layout, not a new mutation algorithm.

Unlike the earlier read-path/PreparedRead diagnostics, this build uses the
**default release CPU target**, with `RUSTFLAGS` empty. The same flags apply to
both candidates. Cross-experiment raw rates from different flags/builds must
not be combined into a single ranking.

```sh
RUSTFLAGS='' cargo build --manifest-path experiments/Cargo.toml --release --no-default-features --bin native_inline --locked
mkdir -p experiments/results
taskset -c 0-7 experiments/target/release/native_inline 3 500 1024 > experiments/results/native-inline.csv
python3 experiments/summarize_read_paths.py experiments/results/native-inline.csv --output experiments/results/native-inline-summary.csv
```

The historical run produced 36 raw rows and 12 grouped scenarios. The key aggregate data are retained below; raw rows are generated locally. Initial construction
and all 65,536 prefill writes are timed separately as `setup_ns`; neither setup
nor warm-up is included in the throughput interval. Raw rows retain each setup
time, elapsed interval, operation count, CPU time, sample count and sampled
P95/P99/P99.9.

## Results

Throughput below is the median of each scenario's three runs, in millions of
completed logical operations per second. Mixed operations are independently
chosen reads or overwrites with equal probability.

| Workers | Workload | Vec, M operations/s | Inline array, M operations/s | Relative change |
| ---: | --- | ---: | ---: | ---: |
| 1 | Read | 6.856 | 9.443 | +37.7% |
| 1 | Mixed 50/50 | 6.049 | 9.265 | +53.2% |
| 1 | Write | 5.649 | 9.280 | +64.3% |
| 8 | Read | 26.271 | 31.204 | +18.8% |
| 8 | Mixed 50/50 | 15.936 | 18.722 | +17.5% |
| 8 | Write | 15.435 | 18.872 | +22.3% |

Median per-run sampled P99 service times and CPU nanoseconds per completed
operation show the tradeoffs rather than treating throughput as the only metric:

| Workers | Workload | Vec P99, ns | Array P99, ns | Vec CPU ns/op | Array CPU ns/op |
| ---: | --- | ---: | ---: | ---: | ---: |
| 1 | Read | 302 | 247 | 145.86 | 106.55 |
| 1 | Mixed 50/50 | 317 | 252 | 165.32 | 107.92 |
| 1 | Write | 330 | 249 | 177.01 | 107.76 |
| 8 | Read | 483 | 423 | 304.44 | 256.07 |
| 8 | Mixed 50/50 | 921 | 988 | 473.15 | 398.43 |
| 8 | Write | 843 | 774 | 477.85 | 380.44 |

The eight-worker mixed P99 increased slightly despite better median throughput.
The eight-worker inline-write runs ranged from 12.325 to 19.726 M operations/s,
including one slow round below the Vec range of 14.691–15.948 M/s. These are
short, noisy samples, so the positive throughput medians are not a promise of
uniformly improved tails or sustained behavior. The eight-worker inline-read
range was much tighter, 31.007–31.241 M/s, against Vec's 24.784–26.504 M/s.

These percentiles are medians of the separate runs' sampled closed-loop service
quantiles, not a merged-distribution percentile or a fixed-arrival latency.
CPU measurements have the resolution of the process tick counter. Fresh runs generate the full ranges and sample counts.

## Memory layout and interpretation

On the measured 64-bit build, the Vec value object occupies 24 bytes and its
complete table record 64 bytes. The inline array value occupies 64 bytes and
its record 104 bytes. Both fixed shard arrays occupy 128 KiB at 1,024 shards.
Those are exact type/layout sizes, not measured RSS or total retained memory.
The larger inline record also occupies space in unused table buckets, whereas
Vec adds its separate payload allocations. Therefore the experiment does not
claim that the array necessarily reduces total memory by a specified amount.

The result justifies a separately labelled, complete-engine fixed-64-byte
comparison with Kevy and Valkey using the same logical values. It does not
replace the Vec results or prove that a new table algorithm beats the
references. It shows a useful consequence of the existing native-value API:
when an application already has a fixed-size state representation, it can
avoid a payload allocation and an indirection without weakening hashing,
ownership or synchronization.
