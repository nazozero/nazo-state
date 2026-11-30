# Stable-key prepared-read lifecycle diagnostic

This standalone harness uses only the unchanged public API at candidate
`af3f425c13d345e168eddb91dec60ee53baee237`. It models an application that already
owns stable query keys and revisits those identities across requests. It is a
synthetic workload, not a recorded application trace and not a replacement for
ordinary Nazo/Kevy acceptance.

## What is measured

Four modes use the same resident `Store`, the same default `RandomState`, the
same query vectors, the same shuffled access sequence, and consume every value
byte: `ordinary_vec`, `ordinary_slice`, `prepared_vec`, `prepared_slice`.
Compare like query types first. A Vec-versus-slice cross comparison changes
query representation as well as preparation and must be labeled accordingly.

One fixed shuffled permutation of all N query identities is repeated `reuse`
times in one lifecycle. Trace storage is N indices regardless of reuse; this
fixed-order model avoids a 64 MiB trace-residency change at large reuse. Every
identity is accessed exactly `reuse` times in one lifecycle. Each `cycle` pays
fresh handle allocation, hashing/routing, all reads, and handle destruction.
`cycles` amplifies short measurements without increasing handle reuse.

The main `total` pass places clocks only around a complete multi-lifecycle
block. It includes allocation/build/read/drop for prepared modes; ordinary
modes need no handle setup. All resident key/value bytes and query hits/misses are checked before and after
timing. Vec and slice queries are checked to have equal hashes under one shared
independent RandomState. All four modes run forward then in reverse in each
block; the starting mode rotates between blocks. No per-request clocks are
used. The distinct `components` pass times allocation/build/read/drop stages
and is diagnostic only: its instrumentation and stage sums are not substitutes
for the main lifecycle totals.

Memory snapshots run after all timing. They expose process RSS/PSS before,
while handles are resident, and after drop. Allocator retention and sampling
granularity can make RSS/PSS deltas differ from live allocation bytes. Explicit
handle vector capacity bytes, common query backing capacities, common trace
capacity, and oracle payload storage are returned. These are endpoint
observations, not peak memory or a full allocator census.

## Parameters

`--keys 256|65536`, `--key-bytes 16|64|256`, `--shards 64|256|1024`,
`--reuse 1|2|4|8|32|128`, `--cycles N`, `--blocks N`,
`--hit-percent 0|50|100`, `--value-bytes 64`, `--seed N`,
`--components 0|1`.

Defaults: 65,536 queries and resident entries, 16 B keys, 64 B values, 256
shards, reuse 8, one lifecycle per phase, two balanced blocks, all hits, seed 42,
component diagnostic enabled. Miss queries have distinct identities while
resident Store size remains constant.

Build with the project's required Rust 1.100.0, preserving a separate target
directory and this manifest's lockfile; do not rewrite the production lockfile.
The revised harness must be rebuilt and validated before measurement. Main work owns compilation, process isolation, CPU pinning and
experiment receipts.

Example after building:

```sh
nazo-prepared-lifecycle --keys 65536 --key-bytes 16 --shards 256 --reuse 8 --cycles 1 --blocks 2 --hit-percent 100 --seed 42
```

## Adoption arithmetic and limits

For `N` stable identities reused `r` times, compare measured lifecycle totals:

`T_ordinary = N*r*t_ordinary`

`T_prepared = T_allocate + N*t_build + N*r*t_prepared + T_drop`

Preparation pays only when the observed complete lifecycle improves, including
the change in lookup/cache costs caused by handle residency. With a positive
steady-state difference `d = t_ordinary - t_prepared`, an illustrative threshold
is `r > (T_allocate + N*t_build + T_drop)/(N*d)`. This is not a universal
constant: `d` depends on key length, query representation, hit rate, working set,
concurrency and memory pressure. Read/write coexistence and tails need their own
qualification before extending a single-thread result to an application.

There is no additional map lookup here to discover a handle from an incoming
arbitrary key. The modeled application already owns the stable identity. If a
real service must hash a new request key to find its cached handle, include that
lookup and cache lifecycle; do not transfer this result to that different flow.

`PreparedRead<Vec<u8>>` and `PreparedRead<[u8]>` have different pointer metadata.
On the present 64-bit target, expect 24 B and 32 B respectively; report the
harness's actual `size_of` rather than hard-code either as a universal API cost.
The handles borrow Store/query; their backing owners must remain alive and
query Hash/Eq identity must remain stable. They cache neither values nor table
entry locations, so every read still locks, probes, compares keys and checks
TTL. Removing or changing a value, rehashing a table, and explicit shrinking do
not require refreshing the handle. Changing a query identity does.

No default hash, Store layout, TTL, transaction, write, persistence or production
implementation change is part of this diagnostic.
