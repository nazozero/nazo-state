# D: exact script cache recency candidate

Production parent: `c390072ffdecf14382b3b8bde7f8c5929cbe1e28`.
This is an independent cache representation candidate. It does not include
completion-count, VM pooling, compiled user-script caching or another engine.
There is no end-to-end performance acceptance yet.

The first local draft was preserved as `f20babe` on top of identity candidate
`2afc8dda`. That identity candidate has new end-to-end Embedded regressions
and remains unaccepted, so this independent branch starts at c390 instead.
Only the cache representation is transferred. The cache module is byte-for-byte
identical to the standalone-tested draft, but public/full-build/performance
acceptance must use this new parent and candidate pair. No old combination
result is asserted to cover the new pair.

## Why this changes

The parent stores source in `HashMap<String, Arc<[u8]>>` and exact EVAL recency
in `VecDeque<String>`. A successful EVAL or EVALSHA lookup scans up to 500
recency strings, and removing a deque position can move other entries. Pinned
SCRIPT LOAD entries and misses also pass through the scan. The exact LRU
semantics require an ordering, but do not require searching that ordering.

The candidate keeps the same cache mutex and source ownership. A map entry
contains its source and an optional nonzero recency slot. At most 500 slots
form a doubly linked ordering; a free slot uses its existing `next` field for
the free list. Touching a cached EVAL changes a constant number of links.
Pinning removes its slot, repeated pinning does not add another free entry,
and full-cache rollover reuses the oldest slot directly. There is no redundant
active count to update on each touch.

All memory remains demand allocated. `Cache::default()` has zero map/node
capacity. The node Vec has at most 500 initialized slots; allocator capacity
may retain its bounded growth high water mark, just as the old deque did.
Repeated LOAD/pin/eviction never increases that slot high water mark.

## Representation and its costs

The map key is `Box<[u8; 40]>`, the same canonical lowercase SHA1 text formerly
stored in String. Each key still owns one 40-byte allocation. The node stores
the 20-byte digest and two u16 links; encoding and decoding occur only when a
new evictable node is inserted or an old node is evicted. Hot touches do not
encode a digest. This local representation does not change external script
identities or perform any serialized workspace transfer.

On the tested x86-64 target, standalone Rust layout assertions establish:

| Object | Parent | Candidate |
|---|---:|---:|
| Map `(key, value)` tuple | 40 bytes | 32 bytes |
| Retained recency node | 24 bytes | 24 bytes |
| Additional heap key for each active recency item | 40 bytes | 0 |
| Cache header | 80 bytes | 80 bytes |

These are type sizes, not measured RSS or allocator usage. HashMap bucket
counts, allocator rounding, churn, hashing and code layout still affect the
whole process. The fixed boxed key avoids a known negative design: adding a
slot to the old String map makes every pinned entry larger; putting 40 bytes
inline expands sparse hash buckets. The 20-byte node avoids another negative
design: a 44-byte text node would leave a higher retained floor after all
recent entries become pinned. These are layout reasons for the representation,
not a global Pareto claim. A 32-bit target does not have the same String/node
size relation and needs its own memory assessment.

New-node hex conversion and the linked representation add complexity. Their
cost belongs in cold-cache, one-use, rollover and pin/churn measurements. It
must not be excluded by measuring only warm hits.

## Preserved behavior

- EVALSHA still performs the parent's UTF-8 check and ASCII lowercasing, and
  lookup returns only the source Arc. Prepared remains byte-for-byte identical
  to c390, including its original source digest computation. This change does
  not include the EVALSHA identity-reuse candidate or separately optimize
  normalization.
- SCRIPT EXISTS retains the parent's UTF-8 and exact-case membership rules;
  checking existence does not promote recency.
- The first source stored under an identity remains unchanged, including a
  repeated identity with different source bytes. A pinned entry never becomes
  evictable again because it is subsequently passed to EVAL.
- Compilation/remember ordering stays at the original call sites. Failed
  compilation does not add an EVAL source; an ordinary Lua runtime error after
  successful compilation still leaves the source remembered.
- SCRIPT FLUSH still replaces the whole cache and resets the same Lua library
  configuration at the same original atomic boundary. In-flight source Arcs
  retain their owner until those uses end.
- No script VM, function state, command admission, storage, WAL, callback or
  reactor interface changes. No new unsafe code or dependency.

## Current validation and remaining gates

Six standalone cache tests compiled with Rust 1.100.0 and passed against the
candidate production logic. They include 1,048,576 operations across four
distributions and four seeds, compared with the parent's HashMap/VecDeque
algorithm. The model checks contents, first-source preservation, pin state,
exact LRU ordering, links, active/free disjointness and slot reuse. Separate
tests cover 0/1/499/500/501 boundaries, 20,000 additional pin/churn operations,
query spelling, digest round trips, zero initial capacity and Arc lifetime
after eviction/flush. The final follow-up layout-only assertion passed for
24-byte nodes, 32-byte map tuples and the 80-byte header; it did not change
production or the million-operation oracle.

This standalone gate is not a full server build, public protocol validation,
default-release validation, or Embedded/TCP performance result. Root session
D owns the common public parent/candidate oracle, exact feature/build
identities and full end-to-end experiment. A retains integration ownership.
Full/reduced capability behavior, source/manifest identity, normal recovery,
and the ordinary non-Lua controls must remain explicit in those results.
