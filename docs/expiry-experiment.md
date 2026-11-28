# Expiration-index experiment

The conservative per-shard deadline bound is a good fit for renewal-heavy state with small shards. It is **not universally optimal**: with one large shard and sparse expirations, the bounded generation heap completed the measured work **10.46× faster**. This experiment evaluates existing techniques and does not claim a new expiration algorithm.

The corrected experiment was produced by [expiry.rs](../experiments/src/bin/expiry.rs). The key aggregate results and reproduction command are retained below.

## Equivalent behavior and implementation choices

All three implementations use the same primary `HashMap<u64, Record>`, native `u64` values, deterministic hashing, initial state, renewal trace, and logical clock. `Record` contains value, deadline, and generation in every implementation so the primary-table layout stays constant. The generation field is semantically necessary only for the heap. The experiment isolates the expiration index; it does not measure the production store's locks, clock calls, transport, or persistence.

| Strategy | Renewal / replacement | Expiration maintenance | Extra index |
|---|---|---|---|
| Conservative lower bound | Lower the shard's next deadline if necessary | Skip shards before that deadline; otherwise scan resident entries and recompute the minimum | One optional deadline per shard |
| Generation heap | Push a deadline/key/generation timer when the deadline changes | Pop due timers; remove a key only if generation and deadline still match | Lazy min-heap, rebuilt before exceeding 4× live entries |
| Exact BTreeSet | Remove the old deadline/key pair and insert the new pair | Remove the ordered due prefix and its matching keys | Exactly one deadline/key pair per live key |

A value rewrite with an unchanged deadline reuses its existing timer identity in **all** implementations. Reusing a generation in this case is safe because expiry belongs to the unchanged deadline; changing a deadline uses a fresh generation. This avoids making the heap or tree do unnecessary index work in the concentrated-expiry trace.

Heap rebuilding is bounded, not an unbounded stale-timer baseline. It clears and refills the same allocation from live records. A shrinking keyspace also triggers rebuilding when necessary after expiry. Retained `BinaryHeap` capacity is reported separately: peak capacity was 262,144 timer slots in the renewal traces and 65,536 in the concentrated-expiry trace. Entry counts are not RSS measurements; tree node overhead and allocator capacity are not represented by those counts.

## Workloads and timing

Each measured run starts with 65,536 keys and applies 500,000 updates. There are three rounds, both 256-shard and one-shard configurations, and all three strategies: **54 runs**. Strategy execution order rotates across rounds. Each run warms the chosen update path with 4,096 updates, then reconstructs the same initial state before measurement.

The clock advances one logical tick per block of 512 updates. A full maintenance pass occurs before each block and once after the final block. There are no sleeps or real-time waiting in the timed workload. These are real elapsed-time measurements of a deterministic trace, not simulated CPU timings.

- **Long TTL, repeated renewal:** deadlines remain beyond the trace horizon. This measures renewal cost and stale-index management without physical expiration.
- **Sparse short TTL:** 657 keys, approximately 1%, receive deadlines 1–31 ticks away; the rest have long deadlines. Short-lived keys are selected by an independent mixed key hash and occupy 239 of 256 shards. This avoids correlation with the low key bits used for sharding. The trace removes 4,935 expired entries.
- **Concentrated expiry:** all original keys expire at tick 400; later insertions expire at tick 2,000. The trace removes all 65,536 original entries together. Of 500,000 writes, 435,170 preserve their existing deadline and correctly skip index changes.

Renewal throughput includes heap rebuilds performed on renewal. Maintenance total is scheduled sweep time plus those renewal-triggered rebuilds. Total measured time is renewal time plus scheduled sweep time; rebuilds are not counted twice. Trace generation, initial loading, warmup, correctness checks, and statistics output are outside these timings.

A maintenance event is a **full pass over the selected shard count**, or one renewal-triggered heap rebuild. The production store can schedule fewer shard positions per call; this experiment's full-pass maximum is not a bound for a smaller maintenance budget. Times use `Instant` and include descheduling in the virtual machine. They are neither P99 estimates nor a hard latency guarantee.

## Results with 256 shards

Renewal throughput, maintenance total, and total measured time are three-round medians. The largest maintenance event and peak auxiliary entries are the **maximum observed across all three rounds**, not medians of maxima.

| Workload | Strategy | Renewal Mops/s | Maintenance total ms | Largest maintenance event ms | Total measured ms | Peak auxiliary entries |
|---|---|---:|---:|---:|---:|---:|
| Long TTL, repeated renewal | Lower bound + scan | 35.259 | 0.221 | 0.029 | 14.441 | 256 |
| Long TTL, repeated renewal | Generation heap, rebuild at 4× | 16.990 | 2.668 | 0.200 | 30.564 | 246,384 |
| Long TTL, repeated renewal | Exact BTreeSet | 3.464 | 1.473 | 0.115 | 145.797 | 65,536 |
| Sparse short TTL | Lower bound + scan | 34.057 | 4.324 | 0.087 | 19.005 | 256 |
| Sparse short TTL | Generation heap, rebuild at 4× | 19.594 | 4.134 | 0.323 | 28.394 | 243,726 |
| Sparse short TTL | Exact BTreeSet | 3.701 | 2.109 | 0.311 | 137.203 | 65,536 |
| Concentrated expiry | Lower bound + scan | 35.432 | 0.962 | 0.716 | 15.049 | 256 |
| Concentrated expiry | Generation heap, rebuild at 4× | 36.017 | 4.518 | 4.526 | 18.401 | 65,536 |
| Concentrated expiry | Exact BTreeSet | 23.935 | 6.209 | 5.027 | 27.280 | 65,536 |

For long-lived frequently renewed entries, the bounded heap needed 2.12× the lower-bound scheme's total measured time; the lower-bound scheme retained only 256 auxiliary deadlines. The concentrated-expiry workload is much closer after giving every implementation the unchanged-deadline fast path. The heap slightly led renewal throughput there; the scan completed the full expiry pass sooner.

## One large shard exposes the scan's weak case

| Workload | Strategy | Renewal Mops/s | Maintenance total ms | Largest maintenance event ms | Total measured ms | Peak auxiliary entries |
|---|---|---:|---:|---:|---:|---:|
| Long TTL, repeated renewal | Lower bound + scan | 37.589 | 0.034 | <0.001 | 13.335 | 1 |
| Long TTL, repeated renewal | Generation heap, rebuild at 4× | 16.145 | 1.625 | 2.342 | 31.009 | 262,144 |
| Long TTL, repeated renewal | Exact BTreeSet | 2.325 | 0.076 | 0.001 | 215.093 | 65,536 |
| Sparse short TTL | Lower bound + scan | 19.277 | 236.124 | 8.780 | 270.626 | 1 |
| Sparse short TTL | Generation heap, rebuild at 4× | 21.956 | 3.940 | 0.751 | 25.871 | 259,840 |
| Sparse short TTL | Exact BTreeSet | 2.571 | 0.697 | 0.103 | 195.243 | 65,536 |
| Concentrated expiry | Lower bound + scan | 37.573 | 0.682 | 0.872 | 13.989 | 1 |
| Concentrated expiry | Generation heap, rebuild at 4× | 36.610 | 8.678 | 9.078 | 21.240 | 65,536 |
| Concentrated expiry | Exact BTreeSet | 21.088 | 6.260 | 6.208 | 29.971 | 65,536 |

Sparse expiration is the decisive counterexample. The lower-bound scheme scanned **62,690,006 resident entries** over 965 due scans to remove 4,935 expired entries. The heap examined **5,531 due candidates**; the exact tree examined 4,935. Heap reconstruction adds work not included in the due-candidate count, but that work is included in the measured totals.

With 256 shards, the scan examined **1,319,849 entries** over 5,197 due shard scans. The smaller scan footprint changed the tradeoff: the lower-bound scheme had lower total measured work time than either indexed variant in this specific trace. Sharding reduces scan size; it does not turn a scan into a fixed-time operation.

## Correctness checks

An independent dense-vector oracle evaluates logical visibility using `deadline > now`, regardless of physical reclamation. Each run validates 33 snapshots, including its final live count and key/value/deadline checksum. All **1,782 snapshots** matched. The final states below are identical across strategies, shard counts, and rounds:

| Workload | Final live keys | Final state checksum | Rolling trace checksum |
|---|---:|---|---|
| Long TTL, repeated renewal | 65,536 | `1eb7a803291c994a` | `1f16bbf99ca1d830` |
| Sparse short TTL | 64,948 | `da9bb6416322ab39` | `c3f6852faa7caf64` |
| Concentrated expiry | 64,830 | `3474df0e50d8f340` | `6922be80fd45c87b` |

These checks validate the tested sequential expiration traces. They are not a concurrency proof; concurrent transactions and process-kill recovery have separate engine tests.

## Experimental correction

The first run was superseded. Review found two avoidable biases: short-lived keys selected with `key % 100` occupied only 64 of 256 low-bit shards, and unchanged deadlines caused redundant heap/tree updates. Both were corrected before the final run. Only the corrected run supports the tables and conclusions above.

## Design consequence

Keep the simple lower-bound mechanism for the initial engine, with its scan cost documented. Its renewal path and auxiliary metadata are small, and it performed well with 256 shards in all three tested traces. The host must still budget maintenance and choose shard granularity for its dataset.

An indexed expiry structure is a meaningful alternative when large shards contain mostly long-lived keys and a small, continuous stream of short-lived keys. The one-shard sparse trace demonstrates this directly. Introducing an adaptive policy or a second production expiration engine would need a demonstrated target workload and another experiment; these results do not justify that extra machinery yet.

## Reproduce

From the repository root:

```sh
cd experiments
cargo build --release --locked --bin expiry
mkdir -p results
./target/release/expiry 65536 500000 3 256,1 > results/expiry-reproduced.jsonl
```

The positional arguments are key count, update count, round count, and comma-separated power-of-two shard counts. Use the default update count when reproducing these workloads so the trace crosses the concentrated expiry at tick 400. The final source SHA-256 is `aded8a3ee557b677d64ea8573f9be663f4110a9040a3ac7bb25c40056772a6ab`. This run used Rust 1.100.1 on an Intel Xeon Platinum 8573C virtual machine, single-threaded, in a coordinated window without another benchmark running.
