# Whole-operation allocation census

This is a single-thread allocation and native-lifecycle check, **not a performance
benchmark**. It independently uses the complete F Baseline stored in
`../harness/src/baseline.rs` and the current root `nazo_state::Store` candidate.
The Baseline source is byte-identical to `ac8f724:src/store.rs`.

## Method

`GlobalAlloc` forwards all calls to `System`. Non-allocating thread-local Cells
count only the one public operation between `measure` enable/disable. Counts
include requested allocation/deallocation sizes; reallocations have separate
old/new requested byte fields. No counters are inferred from source or throughput.

Each case creates a 16-shard Store with capacity 128 before counting, using two
keys routed to shards 0 and 1 with the same fixed hasher. It first completes an
unreported warmup case in a separate Store. A fresh preallocated Store is then
used for each of three formal repetitions. New insertion is deliberately below
capacity: this isolates transaction ownership storage from table growth.

The eight operations are an overwrite pair, two new insertions, deletion of two
existing keys, replacement plus deletion, deletion plus insertion, a read-only
pair transaction, a point read, and an update returning Keep. The public operation
creates new values in its callback, so Vec64 payload allocation is included.
Old-value destruction performed by the operation is included too. Initial values,
store/table construction, final validation, final Store destruction and CSV
formatting occur outside the allocation-counted interval.

All payload types are non-Clone, with exact Drop bookkeeping using a unique id
per value. Scalar is 8 B; Vec64 is a 32 B native object owning 64 B; Inline4096 is
an actual 4,104 B native object (`id + [u8;4096]`), with **no Box or heap payload
allocation**. Every payload's content and live identity is checked before
retirement and on final verification. After final synchronous Store Drop, each
created id has exactly one recorded Drop and LIVE is zero. These Drop checks add
instrumentation work, so their execution times are not admissible performance
measurements.

## Results

The 144 formal rows (2 implementations × 3 payloads × 8 operations × 3 repeats)
are in [results.csv](results.csv). All three repetitions have exactly equal
counts for every condition. All 342 formally created values are destroyed once;
all rows finish with LIVE=0. Every operation reports zero reallocations.

The table reports baseline → candidate. Bytes are the sum of allocator-requested
sizes during the public operation, not resident memory, copied bytes or peak RSS.

| Payload | Operation | Alloc calls | Alloc bytes | Dealloc calls | Dealloc bytes |
|---|---|---:|---:|---:|---:|
| scalar | overwrite_pair | 3 → 1 | 128 → 32 | 3 → 1 | 128 → 32 |
| scalar | all_new_pair_without_growth | 3 → 1 | 128 → 32 | 3 → 1 | 128 → 32 |
| scalar | all_delete_pair | 3 → 2 | 128 → 112 | 3 → 2 | 128 → 112 |
| scalar | mixed_replace_delete | 3 → 2 | 128 → 112 | 3 → 2 | 128 → 112 |
| scalar | mixed_delete_insert | 3 → 2 | 128 → 112 | 3 → 2 | 128 → 112 |
| scalar | read_pair_keep | 1 → 1 | 32 → 32 | 1 → 1 | 32 → 32 |
| scalar | read_point | 0 → 0 | 0 → 0 | 0 → 0 | 0 → 0 |
| scalar | update_keep | 0 → 0 | 0 → 0 | 0 → 0 | 0 → 0 |
| vec64 | overwrite_pair | 5 → 3 | 352 → 160 | 5 → 3 | 352 → 160 |
| vec64 | all_new_pair_without_growth | 5 → 3 | 352 → 160 | 3 → 1 | 224 → 32 |
| vec64 | all_delete_pair | 3 → 2 | 224 → 160 | 5 → 4 | 352 → 288 |
| vec64 | mixed_replace_delete | 4 → 3 | 288 → 224 | 5 → 4 | 352 → 288 |
| vec64 | mixed_delete_insert | 4 → 3 | 288 → 224 | 4 → 3 | 288 → 224 |
| vec64 | read_pair_keep | 1 → 1 | 32 → 32 | 1 → 1 | 32 → 32 |
| vec64 | read_point | 0 → 0 | 0 → 0 | 0 → 0 | 0 → 0 |
| vec64 | update_keep | 0 → 0 | 0 → 0 | 0 → 0 | 0 → 0 |
| inline4096 | overwrite_pair | 3 → 1 | 16512 → 32 | 3 → 1 | 16512 → 32 |
| inline4096 | all_new_pair_without_growth | 3 → 1 | 16512 → 32 | 3 → 1 | 16512 → 32 |
| inline4096 | all_delete_pair | 3 → 2 | 16512 → 8304 | 3 → 2 | 16512 → 8304 |
| inline4096 | mixed_replace_delete | 3 → 2 | 16512 → 8304 | 3 → 2 | 16512 → 8304 |
| inline4096 | mixed_delete_insert | 3 → 2 | 16512 → 8304 | 3 → 2 | 16512 → 8304 |
| inline4096 | read_pair_keep | 1 → 1 | 32 → 32 | 1 → 1 | 32 → 32 |
| inline4096 | read_point | 0 → 0 | 0 → 0 | 0 → 0 | 0 → 0 |
| inline4096 | update_keep | 0 → 0 | 0 → 0 | 0 → 0 | 0 → 0 |

Overwrite and all-new insertion pairs remove both retirement-container
allocations. A Delete that actually removes a record still needs the deferred
record container, so deletion-containing cases remove one allocation. The guard
container remains one allocation (32 B for a two-key transaction). Point read
and update-Keep stay at zero allocations; the all-Keep pair stays at one.

Vec64 all-new insertion allocates new payloads that remain resident when the
counted call ends, so measured deallocation counts are lower than allocation
counts. The all-delete operation frees payloads created before counting, so the
reverse holds. This is intentional scope accounting, not a leak. Final exact-Drop
checks cover both cases.

The source change's removal of allocator work is thus directly observed. These
counts do not establish a throughput, CPU, P99 or P99.9 improvement. In particular,
reusing staged slots can change moves and generated code for large inline values;
full-path performance controls still decide adoption. Whether Drop runs outside
the locks is validated by separate blocking-Drop tests, not by these counters.

## Identity and reproduction

[RECEIPT.json](RECEIPT.json) pins the compiler, source SHA-256 values, actual release
ELF SHA-256, output SHA-256, fixed Baseline commit and measurement scope. The
candidate source was dirty at this measurement; the SHA-256 of `src/store.rs`, not
an unqualified Git HEAD, identifies it. No binary or target directory is committed.

Use Rust 1.100.0 and an external target directory:

```sh
CARGO_TARGET_DIR=/tmp/nazo-round8-census-target CARGO_INCREMENTAL=0 \
  cargo run --release --locked --offline \
  --manifest-path research/33-full-engine-round8/census/Cargo.toml \
  > research/33-full-engine-round8/census/results.csv
```

The author ran release compilation and all formal census cases successfully, then
strict Clippy (`-- -D warnings`). Reproduction after a candidate source change is
new evidence and must receive a fresh receipt. The measurement does not certify
allocator behavior in another executable or optimization configuration.
