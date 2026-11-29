# Variable-key native-object memory lifecycle

`prototype/src/bin/memory_lifecycle.rs` runs exactly one structure per process:
`orbit`, `explicit`, `residue`, or `hashbrown_boxed`. All use the same
`BuildHasherDefault<DefaultHasher>`, full `Box<[u8]>` keys of 16..=256 bytes,
and a 32-byte non-Clone native value. Hashbrown owns `Box<Value>` so surviving
value addresses have the same stability requirement as the other maps.

Example, after the shared build gate:

```sh
cargo +1.100.0 build --release --manifest-path research/cache-line-orbits/prototype/Cargo.toml --bin memory_lifecycle
research/cache-line-orbits/prototype/target/release/memory_lifecycle orbit 131072
```

Run each of the four structures as a separate invocation. A small correctness
smoke uses `257` records. The default is `131072` if the count is omitted.
This executable produces six CSV rows and no latency/throughput claim.

## Identical operation sequence

| Stage | Operation and live objects |
|---|---|
| `before` | No map exists; common observation buffers are already allocated and the address-checking vector has been touched. |
| `build` | Request initial map capacity n, then insert n distinct full keys and native values. |
| `delete_half` | Remove every even logical ID, leaving floor(n/2) original objects. Each removed native value is dropped before observation. |
| `shrink` | Call the structure's `shrink_to_fit` equivalent; surviving values must retain their original addresses. |
| `reinsert_mixed` | Reinsert every deleted logical ID with a different full key and a different key length, returning to n live objects. Original odd-ID objects keep their addresses. |
| `drop` | Destroy the map. Requested live map bytes and live native-value count are zero; the common observation buffers remain alive as at `before`. |

For ID i, the original key length is `16 + (73*(i mod 241) mod 241)`.
Reinserted lengths add `121 + i mod 7` modulo 241, so every replacement key
changes size. The final 16 key bytes contain generation and ID. Keys are
reconstructed in a 256-byte stack buffer for queries; there is no second
retained full-key trace or reference map. Insertions allocate the entire key
buffer, and no hash or fingerprint replaces complete key equality.

The address vector stores one `usize` per logical ID and is reported
separately as `checker_address_bytes`. Its pages are written through an
opaque pointer before the baseline, preventing a lazy zeroed allocation from
charging subsequent checker page faults to map growth. The proc-reading
String capacity is also reported. Standard stream/stack/runtime overhead
still belongs to process memory, not the map's requested-byte ledger.

The original odd-ID addresses are checked after deletion, shrinking, and
reinsertion. Deleted objects have ended their lifetimes; their storage may be
reused for new objects and no address-preservation claim applies to them.
All live values have their ID, generation, and padding checked. Global
constructor/destructor counters verify live ownership at each stage and
exact destruction of all `n + ceil(n/2)` constructed values at `drop`.

## Requested-byte ledger

The initial request is n records for every implementation. Actual advertised
capacity and allocation policies can differ and are reported, not forced to
an identical number of raw slots.

- `requested_directory_bytes`: generic maps' descriptor `Vec::capacity()`
  times cell size; hashbrown's `allocation_size()`, including its table
  allocation layout. This uses allocated capacity, not merely occupied cells.
- `requested_auxiliary_bytes`: allocated overflow-counter Vec capacity times
  `size_of::<usize>()`; zero for the hashbrown control.
- `requested_node_bytes`: generic maps' resident count times their complete
  Node layout, including owned-key header/deadline/next metadata; hashbrown's
  separately boxed values use live count times 32 bytes.
- `requested_key_bytes`: sum of complete live key-buffer lengths. Owning key
  headers are already included in the directory or node layout above.
- `requested_map_total_bytes`: the sum of those four categories. It excludes
  allocator headers, size-class rounding, free allocator blocks, and common
  observation buffers.

These are requested live allocations and known directory capacities. They
are not allocated physical pages, malloc usable-size measurements, RSS, or
PSS. No temporary O(n) structural checker is run between observations;
address/value checking uses the retained integer vector and stack key buffer.

## `/proc/self/smaps_rollup` observations

The executable samples RSS, PSS, `Anonymous`, `Pss_Anon`, `Private_Clean`, and
`Private_Dirty` when available, converting kernel kB fields to bytes by 1024.
The `private_anon_bytes` column is filled only if the kernel directly exposes
`Private_Anon` or `Private_Anonymous`. Ordinary `smaps_rollup` often does not:
the value then remains empty. Neither `Private_Dirty` nor `Anonymous` is
silently renamed to this different partition. A missing or unreadable
`smaps_rollup` leaves unavailable observations empty and sets `proc_read_ok`
false.

RSS/PSS cover the whole process, including library/code pages, allocator
state and instrumentation. Their excess over requested bytes is **not an
exact fragmentation measurement**. Differences across stages can reflect
page commitment, table resizing, allocator retention, page sharing, and key
size-class churn. PSS can also change when other processes' sharing changes.

At `drop`, all native map values have been destroyed and the live-byte ledger
is zero. Any RSS/PSS retained then describes the process and allocator state;
it is not evidence of live map entries or, by itself, a memory leak. No
`malloc_trim`, allocator replacement, madvise, forced collection, or production
reclaimer is added. Generic TTL remains the separately tested lazy visibility
behavior and is not expanded by this experiment.

## First source-bound observations

The code was frozen at `1f5f65ca04cfc2580a577368685c71747a0a9521`
after build, Clippy and four isolated n=257 smoke checks. The formal run uses
four separate processes at each of n=131,072 and n=1,048,576. The eight compact
CSVs and their hashes/commands are bound by `results/memory-runs.json`.

At n=1,048,576, MiB means 2^20 bytes:

| Stage | Orbit requested map MiB | Orbit process RSS MiB | Boxed hashbrown requested map MiB | Boxed hashbrown process RSS MiB |
| --- | ---: | ---: | ---: | ---: |
| Before | 0 | 9.145 | 0 | 9.152 |
| Build | 244.000 | 276.664 | 218.000 | 258.668 |
| Delete half | 140.000 | 276.664 | 134.000 | 258.668 |
| Shrink | 122.000 | 258.664 | 109.000 | 233.668 |
| Reinsert with different key sizes | 244.000 | 286.062 | 218.000 | 263.516 |
| Drop | 0 | 254.059 | 0 | 213.512 |

The explicit and residue controls have the same requested-byte totals as
Orbit in this trace, with raw RSS/PSS also retained. Every structure drops
exactly 1,572,864 constructed native values. There are 524,288 stable surviving
addresses checked after deletion and shrinking, and 1,048,576 live addresses
checked after reinsertion. Both this size and the smaller size passed all
six-stage invariants.

The common observation vector alone occupies 8 MiB at this size and remains
alive in the final row. Generic nodes pay their actual key-header, deadline
and chain fields; boxed hashbrown has a different node layout. Thus the
cross-structure difference is a whole-fixture cost, not proof that permutation
encoding itself consumes 26 MiB more. The internal Orbit/Explicit/Residue
controls isolate that claim more closely.

These are **stage endpoints**. They do not sample the temporary overlap of
old and new directories or staged hash vectors during rehash, and therefore
do not establish peak memory. Increased post-reinsert RSS with the same live
requested-byte total is evidence of changed process/allocator state under
this lifecycle. It is not an exact allocation-fragmentation measurement.
