# Concurrent-map candidate experiments

This is an architecture screening experiment, **not an end-to-end state-store benchmark**. It measures native `u64` lookup and replacement of existing keys. It does not implement TTL, transactions, persistence, growth, deletion, or recovery. Do not compare these numbers directly with the state-engine or network-service numbers.

## Reproduce

Run the following commands from `experiments/`. Raw CSVs and other generated outputs belong in the ignored `results/` directory; only key aggregate observations are kept in Git.

The resolved dependency versions are in `Cargo.lock`:

- hashbrown 0.17.2
- parking_lot 0.13.0
- Papaya 0.2.5
- scc 3.9.3

```sh
cargo build --release --locked
target/release/nazo-state-candidate-experiments all 1 300 64 1,2,4,8

# Enable the same native CPU features for the harness and every dependency.
# This also enables scc's AVX2 lookup path on the measured x86-64 host.
RUSTFLAGS='-C target-cpu=native' cargo build --release --locked
target/release/nazo-state-candidate-experiments hashbrown_mutex,hashbrown_rwlock,scc,papaya_batch256 3 500 64 1,8
target/release/nazo-state-candidate-experiments hashbrown_mutex,hashbrown_rwlock 3 500 256 1,8
target/release/nazo-state-candidate-experiments hashbrown_mutex,hashbrown_rwlock 3 500 1024 1,8
```

Arguments: comma-separated backends (or `all`), rounds, measured milliseconds per case, power-of-two shard count, comma-separated worker counts. The shard count is ignored by Papaya and scc but is present in the CSV to identify the run.

## Method

All maps use the same `std::collections::hash_map::RandomState` seed within one invocation; there is no insecure identity hasher. The table is prepopulated with 65,536 keys. Workers use independently seeded deterministic xorshift generators. The mixed operation stream is identical in shape for every backend. Reads return the native value; writes replace an existing native value. Keys and values are passed through `black_box`.

Each case warms for 30 ms, reaches a separate ready barrier, then starts the measured section at a second barrier. Thread creation and warmup are excluded from the interval. A clock check occurs every 256 operations. One in 512 operations has its latency sampled with `Instant`; its duration includes key/operation selection and the map operation. Throughput includes sampling overhead. CPU time is read from `/proc/self/stat`; the measured Linux host uses 100 clock ticks per second. This is coarse process CPU accounting, not a CPU-cycle profile. Quantiles describe the sampled closed-loop operation durations, not externally scheduled arrival latency. **The periodic latency sampler can alias periodic reclamation (seize retires batches of 32 on this host); the candidate CSV tail estimates are diagnostic, not accurate tail comparisons.** The complete-engine benchmark uses an independent random sampling stream. The first 300-ms screening CSV predates the added `shards` column and Papaya batch variant; it used 64 shards and per-operation pins.

`hot90` sends approximately 90% of accesses to 64 keys; the other accesses use the complete key range. Uniform and hot streams are both shared across workers. Values change without changing the keyset.

The std-map candidates hash twice (shard selection, then HashMap lookup). The hashbrown candidates hash once, select a shard with bits starting at bit 32, and use `HashTable<Entry>` with the cached hash for growth. The shard bits do not consume SwissTable's highest seven hash bits, which it uses for its control-byte fingerprint. Each lock/table object is aligned to 128 bytes. Papaya has a per-operation guard candidate and a candidate which releases its guard after each 256-operation block; the latter does **not** retain a guard for the complete run.

## Scope of the decision

Use these measurements to choose the next complete-engine candidate. The map that wins read-heavy lookup need not win mutation, TTL churn, or multi-key transactions. scc and Papaya do not provide the store's multi-key isolation by themselves. An engine that adds an external lock must measure that actual path. A single short run cannot establish sustained stability, and the sampled tail estimates should not be used as exact end-to-end P99.9 claims.

## Follow-up: Papaya fast-barrier sensitivity

The original default-feature run showed very low Papaya mutation throughput. A controlled feature experiment substantially changed that result. The same Papaya 0.2.5 and seize 0.5.1 sources were compiled with `fast-barrier` disabled. This selects the library's portable sequentially consistent barriers; it does not remove memory-ordering or reclamation guarantees. Both variants used native CPU features, eight workers, 64K keys, three 300-ms measured rounds, and the same workloads.

Median throughput for the 256-operation guard candidate, in Mops/s:

| Access pattern | Reads | Default fast-barrier | Portable SeqCst barriers |
|---|---:|---:|---:|
| Uniform | 99% | 52.55 | 104.58 |
| Uniform | 50% | 1.11 | 12.09 |
| Uniform | 0% | 0.56 | 6.77 |
| 90% within 64 keys | 99% | 19.43 | 133.37 |
| 90% within 64 keys | 50% | 0.87 | 12.64 |
| 90% within 64 keys | 0% | 0.44 | 6.84 |

The per-operation guard variant can also be reproduced using the commands below. These are short experiments in the recorded environment, not predictions for bare-metal servers. The A/B result isolates the barrier configuration as a major cause of the observed difference. Source inspection shows the Linux fast-barrier path chooses an expedited system barrier or fallback; it does **not**, by itself, establish which instruction or kernel path consumed a measured percentage of CPU.

```sh
RUSTFLAGS='-C target-cpu=native' cargo build --release --locked
target/release/nazo-state-candidate-experiments papaya,papaya_batch256 3 300 64 8
RUSTFLAGS='-C target-cpu=native' cargo build --release --locked --no-default-features
target/release/nazo-state-candidate-experiments papaya,papaya_batch256 3 300 64 8
```

`strace` could not trace the owned benchmark process because `ptrace` returned `EPERM`. A `perf record -e cpu-clock -F 99 -g` attempt completed but produced zero samples;  Consequently there is no sampled call-stack profile to support an allocation-versus-reclamation CPU percentage. The feature experiment is the measured evidence. The initial default-feature write collapse must not be described as an inherent limit of Papaya or lock-free algorithms.

## Follow-up: production-shaped read paths

[read-paths.md](read-paths.md) records the later 16-byte-key / 64-byte-payload
experiments: larger shard counts, Mutex/RwLock, 64-byte record alignment,
precomputed strong hashes, immutable Papaya values and stable mutable Papaya
entries. These use independent random latency sampling and retain a precisely
identified production baseline snapshot. The document separates incomplete
map diagnostics from complete-engine results and describes the actual public
`PreparedRead` follow-up, including preparation time and handle-array memory.

