# Embedded runtime-key read controls

Run on Linux x86-64 with Rust 1.100.0 and the dependencies from the candidate's Cargo.lock already downloaded. An online machine can populate that cache with `cargo +1.100.0 fetch --locked --manifest-path /path/to/candidate/Cargo.toml`. The driver performs all measured builds with `--offline`. Choose an allowed guest CPU, and use a candidate checkout whose src/store.rs hash matches the selected evidence/identity.json. From this native directory the final strong-control reproduction is:

```sh
CARGO_TARGET_DIR=/tmp/nazo-f82/native/v3 python3 run.py --crate /path/to/v3 --output replay-v3 --with-p10 --dynamic-name read_many_dyn --cpu 3 --rounds 12
python3 summarize.py replay-v3 > replay-v3/TABLES.md
```

For the initial dynamic implementation, the original six-round control used the command below. The separate 12-round P10 control for that implementation adds `--with-p10 --dynamic-name read_many --rounds 12` and writes to a separate directory.

```sh
CARGO_TARGET_DIR=/tmp/nazo-f82/native python3 run.py --crate /path/to/candidate --output evidence --cpu 3 --rounds 6
python3 summarize.py evidence > TABLES.md
```

The driver fixes the Rust toolchain, checks its release and builds from the candidate's Cargo.lock with no new library dependencies. The evidence includes source and binary hashes. The measured implementation of Store::read_many is identified by the SHA-256 of src/store.rs in each identity file.

Each process pins one caller to logical CPU 3 and runs the same methods on a shared Store with production RandomState and no competing writer. Each scenario uses a fresh store and hash seed per process. One configured shard forces all inputs onto one lock. 256 configured shards allow natural key dispersion and collisions. The benchmark cycles over 32 prebuilt requests with deterministic hits and misses (keys congruent to 3 modulo 5 are absent). The inputs and values are u64. Direct comparisons do not charge a method for cloning an owned byte key. The dynamic method accepts a prebuilt slice of borrowed keys. The fixed transaction accepts by-value Copy keys and returns Keep for every item. A checksum check compares all methods against the number of present input positions before measuring them.

- **dynamic** calls the public read_many with runtime length and counts the ordered Option references supplied to the visitor.
- **transaction** receives distinct keys and their occurrence counts precomputed outside timing. For repeats this represents a caller which already knows the normalized input. The method supplies a favorable lower bound for that route. It still obtains the native, isolated all-Keep transaction on every operation. The reference service's exists_n uses transaction. P10 also provides a research-only static shared-lock API on a separate branch. The strong controls below include that implementation.
- **normalize_transaction** reconstructs unique keys and counts at runtime on every call using stack storage, sends the resulting fixed array to transaction, and applies occurrence weights inside the callback. This control is included for the repeated schedules (8 positions / 1 unique and 63 / 4). It evaluates a u64 native caller with dispatch support for these two resulting arities. The wire decoder and its byte-key allocations are measured separately by the service harness.
- **static_p10** is the exact fixed-arity read method from [P10's handoff patch](https://github.com/nazozero/nazo-state/blob/5b0749b2/research/33-read-intent-round10/handoff/core-only.patch). In a temporary benchmark-only checkout the driver inserts only the Store method and changes two identifiers, the method declaration `read_many` and the call in its compile-fail rustdoc example, to `static_read_many`. Its executable body, per-key time logic, const array arguments/results and Vec-based shared-guard storage are byte-for-byte from the patch. Both dynamic and P10 receive the same raw ordered positions in the same process. P10 handles duplicates natively, with no caller-side deduplication.
- **single** calls the existing public read on one key. It serves as the direct scalar control for read_many with one input.

The methods rotate order in independent fresh processes, six for the initial control and twelve for each P10 comparison. Each method warms up with 2,000 operations. The throughput pass uses a fixed 85,000 calls for short inputs or 20,000 for 63 positions, elapsed wall time and Linux thread CPU time. The separate latency pass times 8,192 calls individually per row with Instant. The table lists medians of the per-run measurements, including per-run percentile medians. Each per-run P99.9 has about eight observations in its upper tail. These are closed-loop, uncontended API-call latencies and include timer overhead. Guest scheduling and concurrent activity can influence those wall-clock tails. This run does not measure L1I misses, isolated physical cores or production p99.9 guarantees.

A second release build enables a counting allocator and performs 2,048 measured calls per row after setup and warm-up. Allocator counters are absent in the timing binary. Each dynamic call in the retained matrix allocated zero heap bytes. Each all-Keep transaction allocated one guard vector of 16 bytes per distinct argument, even for a one-shard configuration.

[v3 paired controls](v3-p10/TABLES.md) and [v1 paired controls](v1-p10/TABLES.md) give the P10 comparisons. Each directory contains per-round measurements and hashes. Ratios are medians of same-table, same-round pairs. Dividing marginal medians can give a different value. For v3 at 256 configured shards, dynamic/P10 CPU ratios on 2, 8 and 63 distinct positions were 1.401, 1.104 and 1.198. For 63 positions with four distinct keys the ratio fell to 0.251, while the stack-normalize-then-transaction control used 1/1.440 of the dynamic CPU/op in paired rounds. Every P10 row allocated once, 16 bytes per input position. These controls retain the case for fixed-arity reads and separately establish a free-of-heap runtime-length API. The u64 controls have cheap equality checks and give no bound on total bytes compared for long-prefix byte strings.

[TABLES.md](TABLES.md) gives the initial six-round aggregates. [timing.jsonl](evidence/timing.jsonl), [allocation.jsonl](evidence/allocation.jsonl) and [identity.json](evidence/identity.json) retain per-round values, allocation totals and provenance.

## Direct one- and two-key variant

The last native control uses exactly the v3 harness and P10 control, replacing the tested crate with the direct one- and two-key variant. Its unmodified src/store.rs SHA-256 is `27e649f8ef76fed7ace5f9c217db9cc478f0a0504394d4fdbfcac0f6118e1172`. Reproduce with the v3 command above, using the variant checkout as `--crate` and `pair-replay` as `--output`. The [paired table](pair-p10/TABLES.md), [timing rounds](pair-p10/timing.jsonl), [allocator totals](pair-p10/allocation.jsonl) and [source/binary identity](pair-p10/identity.json) fix this measurement.

On two distinct keys its within-round CPU ratio to P10 was 0.515 with one configured shard and 0.510 with 256, faster in all twelve rounds at both settings. With 256 shards the median dynamic P95/P99/P99.9 was 60/70/140 ns, versus 81/95.5/190 ns for P10. For eight distinct keys on 256 shards P10 retained an advantage (dynamic/P10 CPU 1.181). For 63 distinct keys the ratios were 1.970 and 1.151 with one and 256 shards respectively. With 63 positions and four distinct keys on 256 shards, the ratio was 0.257 to P10 and 1.576 to runtime normalization followed by the fixed transaction. All dynamic rows still allocated zero bytes.
