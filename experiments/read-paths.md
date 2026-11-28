# Read-path experiments after the first engine implementation

These experiments investigate ordinary borrowed-read cost. They do not replace
the complete Nazo/Kevy/Valkey engine comparison. The initial engine tuning also
exposed a workload-generator defect: its worker seeds differed by one SplitMix
step, so the workers visited shifted versions of the same stream. Those old
engine samples are superseded. The experiments here use a different worker
offset (`0x100000001b3`), independent key/operation/sample streams, and reset them
after warm-up; they do not inherit that adjacent-stream defect.

## Reproduction and scope

Run from the repository root:

```sh
RUSTFLAGS='-C target-cpu=native' cargo build --manifest-path experiments/Cargo.toml --release --no-default-features --bin read_paths --locked
mkdir -p experiments/results
taskset -c 0-7 experiments/target/release/read_paths core,rw,mutex,std_rw,aligned,compact,prehashed,papaya,papaya_entry,hash_only 3 350 256,1024,4096,16384 1,8 100 uniform > experiments/results/read-paths-01.csv
taskset -c 0-7 experiments/target/release/read_paths core,rw,aligned,prehashed,papaya,papaya_entry 3 800 256 1,8 100 uniform > experiments/results/read-paths-02.csv
taskset -c 0-7 experiments/target/release/read_paths core,aligned,mutex,papaya_entry,papaya 3 600 256 8 50,0 both > experiments/results/read-paths-03.csv
python3 experiments/summarize_read_paths.py
```

The three commands generate 186, 36 and 60 rows respectively. Only key aggregate results are retained in Git. Dependency versions
come from the independent experiment `Cargo.lock`; all candidates use the same
native CPU build flags. Papaya uses its supported SeqCst barrier path, with the
`fast-barrier` feature disabled following the earlier feature experiment.

`src/baselines/store_read_v1.rs` is a research snapshot of the production source
at `caf11041553edebd95e73bc92c80aa8843f729d0`, before `PreparedRead` was added. Its
header identifies this purpose; the production crate never imports the snapshot.
The old production implementation is kept so future changes do not silently
change the baseline of the recorded experiment.

All cases use 65,536 keys of type `[u8; 16]`, 64-byte owned `Vec<u8>` values, and
the same length + first/last-byte payload inspection as the complete benchmark.
Each round creates one `RandomState` and clones it across all candidates, so
routing and table fingerprints use identical randomly keyed hashes. Its private
OS-random seed is not exposed by `std`; workload RNG seeds and commands are
recorded. There is no unkeyed or weaker-hash candidate.

Warm-up lasts 60 ms, after which all workers start behind a barrier and use the
same timed-phase RNG positions. Latency is sampled with independent probability
1/64, not every fixed number of retirements/operations. CPU time is measured for
the process; the denominator ends at the last worker's actual completion.
Every pure-read run checks `checksum == completed_operations × 304`. Latency
percentiles are sampled closed-loop service times. Results retain every round;
the summary reports medians and observed ranges, not confidence intervals.

Only `core` is the complete production state API. The other maps exercise
existing-key reads/replacements. They do not implement the full transaction,
insertion/deletion, persistence or reclamation contract. `compact` removes TTL
metadata and is solely a layout diagnostic. `prehashed` uses hashes computed
before measurement in a separate array; it changes the caller contract and is
solely a hash-cost diagnostic. Neither is a substitute engine ranking.

## What the A/B established

The broad 350 ms screening showed substantial run-to-run throughput variation
in this shared environment, sometimes approaching 2× despite process CPU usage
remaining close to the eight-core allowance. Small median differences therefore
do not justify changing the engine. The 800 ms confirmation retained the same
problem to a lesser degree; its results are reported without selecting only the
best run.

Median throughput in millions of completed reads/s, 256 shards where applicable:

| Candidate | 1 worker | 8 workers | Interpretation |
| --- | ---: | ---: | --- |
| Production core snapshot | 6.76 | 19.59 | Full ordinary read path |
| Same-record hashbrown + RwLock | 7.19 | 25.40 | Single-key map control |
| Same record, aligned to 64 bytes | 7.19 | 22.39 | No stable improvement over control |
| Precomputed keyed hash diagnostic | 13.00 | 34.63 | Changed caller contract |
| Papaya immutable values | 7.02 | 36.68 | No per-entry read lock |
| Papaya + stable per-entry RwLock | 6.35 | 22.73 | Extra mutable-value protection |

The broad screen had the core ahead of the RwLock control in several cases;
the reversal in the confirmation is further reason not to infer a small
implementation advantage from these short noisy trials. The large, repeated
prehash difference is useful evidence for testing an actual reusable-query API.
It is not proof that all of the difference is isolated hash instructions: the
diagnostic also changes address dependencies and adds a hash-array load.

The measured 64-byte production record has alignment 8, with offsets `value=0`,
`expiry=24`, `hash=40`, `key=48`. A wrapper with alignment 64 preserves its stride
in this particular payload case. Since that wrapper did not show a stable
benefit, these data do not justify a custom allocator, unsafe prefetching or
global record padding. A generic alignment change would also increase the size
of some smaller native-value records.

Increasing the shard count to 4,096 or 16,384 did not produce a robust read
throughput improvement. The fixed padded shard array alone occupies:

| Shards | Fixed shard bytes |
| ---: | ---: |
| 256 | 32 KiB |
| 1,024 | 128 KiB |
| 4,096 | 512 KiB |
| 16,384 | 2 MiB |

These are exact `size_of` totals for the shard objects, excluding each table
allocation, keys, values, and unused table capacity. They are not RSS estimates.

## A mutable Papaya entry is a candidate, not a solved state engine

For eight workers and uniform keys, the follow-up existing-key replacement
experiment measured:

| Candidate | 50% reads, M operations/s | 0% reads, M operations/s |
| --- | ---: | ---: |
| Production core snapshot | 12.85 | 13.56 |
| Papaya immutable values | 7.43 | 4.65 |
| Papaya + stable per-entry RwLock | 15.63 | 16.43 |

The immutable map retained a strong pure-read result but paid for allocation
and reclamation on replacement. Holding a stable mutable value behind its own
lock avoided replacement of the Papaya node and improved this write experiment.
The stable-entry candidate's read advantage mostly disappeared once each read
also acquired that entry's RwLock.

Extending this candidate correctly requires more than adding transaction-only
locks. Deletion must prevent a writer that already found the old node from
updating an unreachable node; readers/writers need a deletion/generation
protocol. Transactions need ordered protection for both present and absent
declared keys. Creating placeholders, retiring them, coordinating table/node
lifetimes, and making ordinary operations obey the same rules all have costs.
Those costs were not measured here. A new engine using this structure remains
an unvalidated research direction.

## Actual prepared-read API

The follow-up `src/bin/prepared_reads.rs` uses the public `Store::prepare_read`
API in the current production source. It compares ordinary `read`, creating a
handle on every call, and preparing one handle per key before repeated reads.
The same timing/seed/sample harness is reused. Raw rows include all-handle
construction time, count and vector capacity in bytes; construction is not
hidden in an ordinary-read result. The reusable handle retains a shard reference,
query reference and keyed hash, not a value, table index or entry pointer.

The handle borrows its originating store/query, so it cannot target another
store and cannot outlive them. Every call reacquires the shard lock, searches
the current table and checks the current deadline. Resize, deletion and
reinsertion therefore preserve ordinary lookup semantics. The query's Hash/Eq
identity must remain stable, including through interior mutability. This is a
caller contract, not an assertion that any shared reference makes interior
state immutable.

Preparation includes allocation and hashing of every key. For sized queries
the handle is 24 bytes on the measured 64-bit target, so a 65,536-key handle
array adds 1.5 MiB. This workload is reported separately from ordinary reads;
one-time queries cannot assume the same amortization.

The actual API experiment completed 18 measurements (three 1-second rounds,
256 shards, one/eight workers) with every read checksum verified:

| Public API mode | 1 worker, M reads/s | 8 workers, M reads/s | 1-worker P99 ns | 8-worker P99 ns |
| --- | ---: | ---: | ---: | ---: |
| Ordinary `read` | 7.268 | 25.634 | 286 | 592 |
| `prepare_read` on every call, then `read` | 7.504 | 26.304 | 272 | 592 |
| Reuse prepared handles | 13.236 | 39.357 | 249 | 563 |

Ordinary and prepare-each results overlap in their observed ranges; creating
and immediately using a handle does not establish a separate optimization.
Reusing handles improved this repeated-query workload by approximately 82%
with one worker and 54% with eight. It removes repeated hashing and routing;
these data do not isolate an instruction-only hash cost.

Every reuse run constructed all 65,536 handles on one caller before warm-up.
The median construction times were 0.787 ms and 0.568 ms in the one/eight-worker
groups respectively; these are separate setup measurements, not parallel
construction. Adding that setup time back to each run's measured interval gives
median throughput 13.222 and 39.335 million reads/s. That amortization includes
handle setup and the measured reads, and excludes value preload and warm-up
just as the ordinary-read measurement does. It is not a cold-start end-to-end
latency measurement.

The reuse groups contain at least 194,021 and 591,814 latency samples per run.
All Pxx values in the table are medians of per-run sampled quantiles. The raw data can be regenerated with the commands below; generated files are not committed.

```sh
RUSTFLAGS='-C target-cpu=native' cargo build --manifest-path experiments/Cargo.toml --release --no-default-features --bin prepared_reads --locked
mkdir -p experiments/results
taskset -c 0-7 experiments/target/release/prepared_reads 3 1000 256 > experiments/results/prepared-reads.csv
python3 experiments/summarize_read_paths.py experiments/results/prepared-reads.csv --output experiments/results/prepared-reads-summary.csv
```

The main benchmark's ordinary engine read rows remain ordinary reads. These
prepared-query results are a separate API experiment, not a replacement row
used to claim that the ordinary engine has passed every reference engine.
