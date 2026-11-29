# Mature sequential storage controls

All controls use hashbrown 0.17.2 with `inline-more`, exact Key equality,
caller-provided hashing, and native owned non-Clone values. Rust borrowing
protects values during an operation; values may move between operations.

| Harness name | Type | Resident rehash | Candidate equality |
|---|---|---|---|
| `direct` | `Direct<K,V,S>` (`HashMap`) | recompute | Key |
| `lean` | `Lean<K,V,S>` (`HashTable`) | recompute | Key |
| `recompute` | `Cached<K,V,S,false,true>` | recompute | full hash then Key |
| `cached` | `Cached<K,V,S,true,false>` | reuse | Key |
| `filtered` | `Cached<K,V,S,true,true>` | reuse | full hash then Key |
| `lazy` | `LazyCached<K,V,S,false>` | reuse | Key |

**Same-layout reuse pair:** `recompute` and `filtered` have the same `repr(C)`
`{ hash: u64, key: K, value: V }` record, full-hash filter and entry API. The
stored hash is observable in both; only resident rehash callbacks differ.
`cached` versus `filtered` isolates the full-hash candidate prefilter.
`lean` versus cached records is a complete field/layout tradeoff, not a
single-instruction claim. Direct HashMap remains an independent strong control.

`Lean`/`Cached` insert via `HashTable::entry`, which in this pinned version calls
`reserve(1)` **before** searching (`src/raw.rs::find_or_find_insert_index`). A hit
at full nominal capacity can grow the table. `LazyCached` changes only insertion:
find a bucket, replace an occupied value, otherwise call `insert_unique`.
The extra absence search buys lazy structural change. The unit test demonstrates
the capacity boundary without claiming a timing winner. Its optional FILTER
parameter defaults to false and matches the corresponding cached control.

`allocation_size()` is hashbrown's requested table allocation, excluding key
and value heaps, allocator overhead and retained pages. `capacity()` is logical
insertion capacity; deletion can change it without changing the physical bucket
count. Neither measurement is RSS/PSS.

Tests cover seven configurations, full-hash collisions, owned native allocation
and exact destruction/extraction, 20,000 differential operations per control,
reserve/shrink/churn, cached layout equality, and eager/lazy hit-only growth.
The unused `Cached<false,false>` configuration is tested but excluded from the
main reuse pair because its unobserved hash store could be optimized away.
No artificial black-box observer is added to any control operation.
