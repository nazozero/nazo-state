# Independent transaction retirement census

This is allocation/lifetime verification, not a throughput or latency benchmark.
It compares the current crate with the immutable F7 source exported by
`git show ac8f72426d1563c524b933df5c50b9980f461033:src/store.rs` into
`../audit/control_store.rs` (SHA-256
`6bdc1a9d2180d465cb3af9a3dc608e66b72e8b0d872275b1939135df79b6b4e9`).

Both implementations run the same two-key transaction paths with real owned
non-Clone values: replacement, insertion, deletion, replacement plus deletion,
Keep, and deletion of absent keys. Storage is reserved and populated before the
counting interval. A thread-local allocator wrapper records actual requests to
the Rust System allocator, including allocation/deallocation sizes and realloc.
This counts all allocations on the measured calling thread, not merely named
containers. Native destructor counts and exact final values are checked.

Small keys/payloads deliberately isolate retirement overhead. The tool does
not claim these counts are general RSS, physical memory, allocator-retained
pages, latency, or large-value costs. New insertion stays within reserved
capacity; production growth remains a separate cost. Allocator instrumentation
must not be used to infer a timing improvement.

Separate synchronization checks hold an old value's destructor open. Another
thread must complete a transaction over the entire same declared key set and
observe all published results before the destructor is released; the original
call must still be waiting for Drop. The destructor never re-enters the store.
Replacement, deletion, and mixed replacement/deletion are checked with both
same-shard and distinct-shard keys. These are finite progress/lifetime checks,
not a proof of fairness or exhaustive weak-memory verification.

```sh
cargo +1.100.0 run --offline --release --manifest-path research/42-complete-engine-round8/census/Cargo.toml -- --iterations 256
```

Every stdout line is JSON. An assertion or timeout fails the process. Bind
results to the current crate's exact source/tree and the exported F7 hash;
results for a later implementation require a new explicit receipt.
