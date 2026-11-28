# Concurrent structure source review

Reviewed on 2026-11-28. Claims below distinguish implementation observations from hypotheses to test. No new algorithm or universal performance advantage is claimed.

## Inspected versions

| Component | Version / immutable source | Files inspected |
|---|---|---|
| Papaya | 0.2.5, `92b44993fa149e68f57cb7b143cd0fb908b6e466` | `src/raw/mod.rs`, `src/raw/alloc.rs`, `src/raw/probe.rs`, `src/map.rs`, `src/lib.rs` |
| scc | 3.9.3, `0225d01d5c809f28da3f7efa80b7bbee85e5fa5d` | Published Cargo package: `src/hash_map.rs`, `src/hash_table.rs`, `src/hash_table/bucket.rs`, `src/hash_index.rs` |
| hashbrown | 0.17.2 | Published Cargo package: `src/control/tag.rs`, public `HashTable` API |

The scc GitHub repository is archived at 3.4.8 and redirects to Codeberg. Research or benchmarks against that GitHub HEAD would miss subsequent fixes. The version above was downloaded through Cargo and its `.cargo_vcs_info.json` was checked. Cached docs.rs search results initially reported older releases; the resolved Cargo version is the authority for this experiment.

Source links:

- [Papaya raw table and operations](https://github.com/ibraheemdev/papaya/blob/92b44993fa149e68f57cb7b143cd0fb908b6e466/src/raw/mod.rs)
- [Papaya table allocation](https://github.com/ibraheemdev/papaya/blob/92b44993fa149e68f57cb7b143cd0fb908b6e466/src/raw/alloc.rs)
- [Papaya quadratic probe](https://github.com/ibraheemdev/papaya/blob/92b44993fa149e68f57cb7b143cd0fb908b6e466/src/raw/probe.rs)
- [Papaya public API](https://github.com/ibraheemdev/papaya/blob/92b44993fa149e68f57cb7b143cd0fb908b6e466/src/map.rs)
- [scc 3.9.3 source package](https://docs.rs/crate/scc/3.9.3/source/)
- [scc HashMap source](https://docs.rs/crate/scc/3.9.3/source/src/hash_map.rs)
- [scc common table operations](https://docs.rs/crate/scc/3.9.3/source/src/hash_table.rs)
- [scc bucket layout and locks](https://docs.rs/crate/scc/3.9.3/source/src/hash_table/bucket.rs)
- [scc HashIndex](https://docs.rs/crate/scc/3.9.3/source/src/hash_index.rs)
- [hashbrown control tags](https://docs.rs/crate/hashbrown/0.17.2/source/src/control/tag.rs)

## Papaya

The table stores a contiguous metadata array followed by an array of atomic entry pointers in one allocation. Each key/value entry is allocated separately. Lookups inspect a byte-sized fingerprint before loading the protected entry pointer. Quadratic probing stops at an empty metadata byte, or searches a newer table when incremental migration requires it. The normal lookup path does not acquire a per-key or per-shard mutex.

The `insert_inner` function allocates a boxed `Entry { key, value }` before looking up the key, including on replacement. An update publishes a new immutable entry through compare-and-exchange. `compute` initializes its candidate allocation lazily, but successful replacement still publishes a new entry and retires the old one. The update function may be retried after contention; callbacks must therefore be pure. The library cannot expose unrestricted in-place `&mut V` while previous readers still hold a reference.

Memory reclamation uses `seize`. Borrowed references are tied to a guard. A long-lived guard can delay reclamation, so batching many operations under one guard has a throughput/memory tradeoff. A benchmark that pins for an entire write-heavy test can artificially suppress reclamation work until after timing and retain large amounts of obsolete data. The screening harness therefore includes both a fresh guard per operation and a guard released every 256 operations.

The default resize mode copies 64 entries incrementally. Resizing is not free of all blocking: allocation of a next table uses a mutex, and a writer encountering an entry being copied can briefly spin then park. Iteration and other aggregate operations call `linearize`, completing pending resizes before traversing. This is not a global consistent snapshot of concurrent mutations.

Expected tradeoffs to measure: strong scalable read path; pointer chasing and per-write allocation; collector work under mutation; CAS retries on hot keys; write and reclamation tail latency; memory retention when consumers hold guards. A borrowed reference is memory-safe but does not mean a transactionally stable view of several keys.

### Experimental correction: barrier configuration matters

The default-feature candidate measurements initially suggested severe mutation degradation at eight threads. Testing Papaya's supported `default-features = false` configuration changed the interpretation. This retains seize's correct portable SeqCst barriers. With one guard per 256 operations, uniform 99/50/0-percent-read throughput changed from 52.55/1.11/0.56 Mops/s to 104.58/12.09/6.77 Mops/s (three 300-ms rounds, eight workers, same native CPU build settings). Only these key aggregate results are retained; rerun the experiment to generate raw CSVs.

The feature A/B establishes sensitivity to the fast-barrier implementation in this environment. It does not justify attributing the entire difference to allocation, lock-free synchronization, or a specific syscall without a successful profile. `strace` was blocked by `ptrace` permissions; `perf record` produced zero samples. The source uses a supported Linux system-barrier strategy when available and portable fences otherwise. Retaining the default-feature result is useful for reproducibility, but the tuned comparison is the relevant counterexample to an overly broad claim that Papaya is necessarily slow for writes.

The candidate harness's periodic 1-in-512 latency sample can correlate with seize's periodic retirement batches. Its tail figures are diagnostic samples and must not be used as precise cross-engine P99/P99.9 evidence. The complete-engine benchmark uses independent random latency sampling.

## scc

`scc::HashMap` is a bucket-locked concurrent table. The bucket array pointer is protected with `sdd`; individual buckets use read/write locking. Each normal bucket holds 32 entries and can extend with smaller linked buckets. The 3.9.3 source describes bitmap-based lookup. Native AVX2 is an explicit build-time performance factor on the measured x86-64 host, so the follow-up matrix builds every candidate with the same `target-cpu=native` setting.

The source path for a read is `read_sync -> reader_sync`: hash once, create an `sdd` guard, load the current array, help deduplicate/migrate if a previous array is linked, lock the target bucket for reading, search, and invoke the supplied closure while locked. An update through `update_sync` acquires a bucket writer and passes `&mut V` to a `FnOnce` callback. Upsert uses an occupied entry and `mem::replace` rather than allocating a new object per overwrite. This is a materially different mutation path from Papaya.

Growth publishes a new array and migrates entries incrementally on later accesses. The table has no fixed application-chosen number of shards: additional buckets reduce collisions between unrelated keys as capacity increases. A fixed 64-shard HashMap should not be assumed competitive with thousands of scc buckets; shard count must be varied, and empty-shard/memory costs must be measured too.

`HashIndex` offers guard-protected immutable, lock-free `peek` and scan paths. Updating an entry clones its key and installs another version. Its documentation explicitly qualifies read linearizability by CPU architecture, so it is not automatically interchangeable with `HashMap` under an architecture-independent strict store contract. The engine must preserve its own advertised guarantees, including on ARM, before selecting that path.

Neither `HashMap` nor `HashIndex` supplies atomic multi-key transactions. Externally locking only transaction calls does not isolate them from ordinary calls. Any such coordination must also participate in ordinary access, and its cost belongs in the engine benchmark.

## Three candidates worth measuring

1. **Sharded mutable inline tables.** Store native values in a safe `hashbrown::HashTable`, hold one short per-shard lock per single-key operation, and acquire a sorted, deduplicated set of shard locks for a transaction. Hash once before locking and reuse the cached hash during growth. Borrow values through a closure while the lock is held. This minimizes mutation allocation, gives clear multi-key isolation, and does not require reclamation epochs. Costs: shared lock traffic on reads, unrelated keys colliding in one shard, stop-the-shard growth, lock retention during user callbacks.
2. **Immutable read-optimized table.** Papaya plus a small TTL-bearing entry; evaluate its actual CAS/collector path. This is a legitimate candidate for read-mostly storage, especially if references are used briefly. Do not claim atomic multi-key updates without extra machinery. A store requiring arbitrary multi-key transactions may lose the advantages that made the bare table attractive.
3. **Fine-grained bucket table.** scc HashMap provides in-place mutation, incremental growth, and bucket locks with high concurrency. The benchmark establishes the headroom of a finer-grained table. Multi-key isolation is the difficult extension: taking several public occupied-entry guards is unsafe as an ordering strategy because distinct keys may map to the same hidden bucket and the table can resize. A global transaction gate observed by all operations is straightforward but must be measured.

These are experiment candidates, not a fixed architecture decision. The first implementation should be retained only if its complete semantics and measured results justify it.

## Hashing detail with practical impact

Avoid hashing a variable-length key once for routing and again for lookup. `HashTable` accepts the already computed hash. Store it beside the entry so a resize need not invoke user hashing again.

Hash-bit selection matters: hashbrown's `Tag::full` uses the highest seven bits of the hash on 64-bit targets. Using those same high bits to select a shard makes control-byte fingerprints within a shard highly correlated. Using the table's low bucket bits for routing also reduces entropy within the shard. The experiment routes with bits beginning at bit 32, leaving the low table-index bits and highest fingerprint bits independent for the tested capacities. This is an application of SwissTable's known layout, not a novel algorithm claim.

## Correctness boundaries for the full engine

- **Borrowing:** a closure such as `FnOnce(Option<&V>) -> R` lets the caller inspect a native value without cloning it or incrementing an Arc count. The lifetime must not escape. Recursively entering the store while holding a callback's lock can deadlock; a transactional view should expose only the already acquired entries.
- **Mutation panic:** direct `&mut V` callbacks can leave an altered value if they panic. If rollback-on-callback-panic is promised, stage replacements and publish only after the callback returns. Mutex poisoning does not roll back changes, and parking_lot intentionally does not poison locks.
- **Generic user code:** `Hash`, `Eq`, serializers, and `Drop` can also panic. Do not claim arbitrary-panic atomicity merely because the main callback is staged. Avoid invoking fallible user code after partial publication, or specify a concrete fail-closed recovery rule.
- **Multi-key atomicity:** sort and deduplicate lock indices; acquire all locks before reading any participating state; ordinary operations must use the same locks. Use a staged mutation set. A transaction-only mutex leaves single-key calls able to observe partial state.
- **TTL timing:** sample the expiration time after acquiring locks. A timestamp taken before a long lock wait can make an expired value appear live. Permanent values can skip clock reading entirely. Cached time cannot silently weaken expiration guarantees.
- **TTL cleanup:** correctness of logical expiration is separate from memory reclamation. A shard-sized sweep is not an entry-count or time-bounded sweep. Lazy timer heaps can grow without bound when long-TTL keys are repeatedly replaced unless stale timer storage is explicitly bounded/reclaimed. Cleanup must not delete a newer replacement using an old timer record.
- **Durability:** publish only after the relevant write-ahead record and synchronization guarantees succeed. Failure after a partial append needs a defined recovery/poisoning rule before another append. Compare equal fsync acknowledgment guarantees rather than comparing buffered writes with synchronous durability.

