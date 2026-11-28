# Reproduction and interpretation

Use the exact official Rust **1.100.0** toolchain. `rust-toolchain.toml` pins it;
`provenance/` records the compiler identity and official manifest checksum.
The root production crate remains at baseline
`306d40af3cbf2fa591ddc7735064078ce2000903`.

```sh
cd research/data-layout
cargo +1.100.0 test --locked
cargo +1.100.0 clippy --all-targets --locked -- -D warnings
cargo +1.100.0 build --release --locked
python3 scripts/run.py --output results/dictionary.csv
python3 scripts/summarize.py results/dictionary.csv --output results/dictionary-summary.csv
```

The runner needs `rustc` 1.100.0 on PATH (or `--rustc`), Python and `taskset`.
It invokes the binary directly, one process at a time, and defaults to CPU 0.
Default matrix: 10 implementations, 6 scenarios, 4 sizes and 5 seeded layouts,
randomized process order. Seeds alter both dataset base and permutations.
There is one aggregate per trial, not a trace per request. Each aggregate is
flushed and synced, allowing `--resume` with the **same arguments plus that flag**.
Resume rejects changed source/compiler/binary/parameters. Inputs and expected
results are generated outside timing; output payloads and presence counts are
checked during/after timing. Every final present and absent key is checked.

## Contracts

| Tier | Implementations | What the numbers compare |
|---|---|---|
| Exact single-thread dictionary | packed page, packed paired page, word page, word paired page, rank page, hashbrown, BTreeMap | Exact native `u64 -> u64`, grow, replace, remove, all key identities. No TTL, locks, transactions or durability. |
| Concurrent-map context | Papaya 0.2.5, scc 3.9.3 | Same observed sequential operations, with their concurrency/reclamation mechanisms retained. Not proof of concurrent superiority. |
| Engine context | Fixed Nazo `Store`, 256 shards, same deterministic hash | Extra production lock/record semantics remain; not a same-feature comparison to unsynchronized prototypes. |
| Separate full engines | Fixed Nazo, Kevy Embedded 7.0.0, Valkey 9.2.1 | Existing memory workload contracts, randomized seeds/order, real Valkey loopback server. No new candidate integration or durability claim. |

`hit` and `miss` report independent requests. `dependent-hit` feeds each actual
payload into the next query, restricting memory-level parallelism; it is still
an aggregate elapsed ns/lookup, not a per-request latency percentile. `churn`
removes/reinserts the same key; `rotate` replaces keys with disjoint twins and
then alternates. Each pair counts **two API operations**. Growth times n inserts
after constructing a map with zero requested capacity, including subsequent
resizing. Initial construction/allocation (including the pages' 16-KiB floor)
is outside timing. It does not measure an individual resize pause or peak
transient memory.

Papaya acquires/releases a pin for each API operation; its result does not
represent a caller that reuses a long-lived guard.

Every hashed dictionary uses the same bijective permutation. This is exact for
u64 and deliberately public/unkeyed; it is not equivalent to the baseline's
default randomized hashing for malicious external keys. BTreeMap retains its
ordered comparison. `baseline` uses the same permutation only as a contextual
hash-cost control; the separate engine harness retains default engine hashes.

## Space and cache claims

`reserved_bytes` includes inline object, primary allocations and actual vector /
overflow capacities. It excludes allocator bookkeeping, payload-owned heaps,
input arrays, process memory and peak old+new storage during resizing. Unknown
memory is blank, not zero. Page `primary_slots` includes slots whose records may
spill to overflow. Thus logical occupancy is n/primary_slots; the physical
primary occupied fraction is (n-overflow_len)/primary_slots.

The host exposes Xeon Platinum 8573C, 64-byte lines, 48-KiB L1D, 2-MiB L2 and
260-MiB L3. Allocation/quota and cache sharing cannot be verified here. Hardware
PMU counters are unavailable. Do not turn the page's 64-byte size into a measured
one-cache-miss claim. Both page encodings occupy exactly 64 bytes; their field
order and generated instructions differ, so the comparison measures the complete
representation choice, not a single isolated instruction cost.

## Separate full-engine reference screen

```sh
cargo +1.100.0 build --release --locked --manifest-path ../../benchmarks/Cargo.toml
python3 scripts/engine_controls.py --output results/engine-controls.csv \
  --valkey-server /absolute/path/to/valkey-server
```

Use Valkey 9.2.1. Default matrix: 3 engines, six workloads, 1/4 client threads,
three trials; each uses 0.25 s warmup and 1 s measurement. Memory-only, 65,536
16-byte keys, 64-byte byte payloads, 256 shards for both embedded engines,
Valkey pipeline 1 / one I/O thread, all processes inside CPU affinity 0–7.
The script checks baseline source identity and retains checksums/invariants,
success/error counts, sampled quantiles, CPU, RSS/PSS and version provenance.
Valkey rates include protocol/transport; no division by TCP cost is attempted.
NX measures claims, including rejected claims; pair transactions are successful
paths on valid integer values. Existing baseline `benchmarks/README.md` defines
each operation in detail. This is a short configuration-specific reference,
not a claim to each engine's best tuned throughput or long-term stability.

Do not run any builds, other benchmarks or resource-heavy tasks concurrently.
Source/binary fingerprints must stay fixed during a phase. Keep only compact
per-trial aggregates and their manifests in git. Do not add binaries, vendored
dependencies, full request traces or profiler dumps.
